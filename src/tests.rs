use super::*;
use windows_sys::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};

fn memory() {
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        m.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            m.cb,
        );
        println!(
            "working {} KiB, peak {} KiB, private {} KiB",
            m.WorkingSetSize / 1024,
            m.PeakWorkingSetSize / 1024,
            m.PrivateUsage / 1024
        );
    }
}

// Draw a controlled fixture in a memory DC. No desktop pixels or clipboard data.
unsafe fn sample(s: &str, point: bool) -> ocr::Crop {
    let (w, h) = (800, 150);
    let dc = CreateCompatibleDC(null_mut());
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let prev = SelectObject(dc, bmp);
    assert!(!bits.is_null());
    let font = CreateFontW(
        -36,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let old = SelectObject(dc, font);
    PatBlt(dc, 0, 0, w, h, WHITENESS);
    TextOutW(
        dc,
        120,
        50,
        wide(s).as_ptr(),
        s.encode_utf16().count() as i32,
    );
    GdiFlush();
    let pixels = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
    SelectObject(dc, old);
    DeleteObject(font);
    SelectObject(dc, prev);
    DeleteObject(bmp);
    DeleteDC(dc);
    ocr::Crop {
        w,
        h,
        pixels,
        point: point.then_some((157., 70.)),
    }
}

#[test]
#[ignore = "requires Windows en-US and ru OCR"]
fn recognition() {
    memory();
    let mut errors = 0;
    for (text, word, expected) in [
        ("Good morning", false, "Good morning"),
        ("Доброе утро", false, "Доброе утро"),
        ("Hello world", true, "Hello"),
        ("Привет мир", true, "Привет"),
        ("Beautiful", false, "Beautiful"),
        ("Спасибо", false, "Спасибо"),
        ("Здравствуйте", false, "Здравствуйте"),
        ("Программа", false, "Программа"),
        ("Language", false, "Language"),
        ("Translation", false, "Translation"),
        ("Сегодня", false, "Сегодня"),
        ("Weather", false, "Weather"),
        ("Пожалуйста", false, "Пожалуйста"),
        ("Window", false, "Window"),
        ("Good morning", false, "Good morning"),
    ] {
        let crop = unsafe { sample(text, word) };
        let t = Instant::now();
        let result = std::thread::spawn(move || {
            let _ap = ocr::Apartment::open().unwrap();
            ocr::recognize(crop, None)
        })
        .join()
        .unwrap();
        println!("{text} -> {result:?}, {:?}", t.elapsed());
        memory();
        if result.as_deref() != Ok(expected) {
            errors += 1;
        }
    }
    assert_eq!(errors, 0);
}

#[test]
#[ignore = "briefly displays a test overlay and uses MyMemory for a fixed phrase"]
fn overlay() {
    unsafe {
        let name = wide("SnapLingua.Test");
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&class);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            name.as_ptr(),
            name.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        assert!(!h.is_null());
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            h,
            icon: view::icon(),
            settings: Settings { from: None, to: 1 },
            selecting: false,
            copy_only: false,
            anchor: None,
            position: POINT { x: 100, y: 100 },
            start: Instant::now(),
            request: 0,
            active: Arc::new(AtomicUsize::new(0)),
            tx,
            rx,
        };
        assert!(tray::notify(h, app.icon, NIM_ADD, ""));
        memory();
        for _ in 0..2 {
            let crop = sample("Good morning", false);
            let now = Instant::now();
            app.select(false);
            println!("Selection visible {:?}", now.elapsed());
            memory();
            app.hide();
            app.start = Instant::now();
            app.show("Reading text…");
            app.work(move |s| {
                let _ap = ocr::Apartment::open().unwrap();
                Event::Read(ocr::recognize(crop, s.from))
            });
            for stage in ["OCR", "Translation"] {
                let (id, ev) = app
                    .rx
                    .recv_timeout(std::time::Duration::from_secs(20))
                    .unwrap();
                assert_eq!(app.request, id);
                if let Event::Read(ref result) = ev {
                    assert_eq!(result.as_deref(), Ok("Good morning"))
                }
                app.event(ev);
                println!("{stage} elapsed {:?}", app.start.elapsed());
                memory();
            }
            assert!(!view::copy_text(true).is_empty());
            app.hide();
        }
        tray::notify(h, app.icon, NIM_DELETE, "");
        DestroyIcon(app.icon);
        DestroyWindow(h);
        memory();
    }
}
#[test]
#[ignore = "uses MyMemory for short phrases in each supported language"]
fn languages() {
    let examples = [
        "How is the weather today?",
        "Доброе утро",
        "Қайырлы таң",
        "Дякую за допомогу",
        "おはようございます",
        "早上好",
        "Bonjour tout le monde",
        "Guten Morgen",
        "Buenos días",
        "안녕하세요",
    ];
    let mut errors = 0;
    for (id, text) in examples.iter().enumerate() {
        let target = if id == 0 { 1 } else { 0 };
        let response = translate::translate(text, None, target);
        println!("{} -> {} {response:?}", LANG[id].0, LANG[target].0);
        let code = LANG[id].0.split('-').next().unwrap();
        if !matches!(response,Ok(ref t) if t.from.starts_with(code) && !t.text.is_empty()) {
            errors += 1;
        }
        if id > 1 {
            let reverse = translate::translate(examples[0], Some(0), id);
            println!("en -> {} {reverse:?}", LANG[id].0);
            if !matches!(reverse,Ok(ref t) if !t.text.is_empty() && t.text!=examples[0]) {
                errors += 1;
            }
        }
    }
    assert_eq!(errors, 0);
}
