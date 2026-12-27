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
        wide(if s.contains("ござ") {
            "Yu Gothic"
        } else if s.contains('好') {
            "Microsoft YaHei"
        } else if s.contains('안') {
            "Malgun Gothic"
        } else {
            "Segoe UI"
        })
        .as_ptr(),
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
        stroke: stroke::Stroke {
            path: if point { vec![(157., 70.)] } else { vec![] },
            radius: 3.,
        },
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
            WS_POPUP | WS_CLIPCHILDREN,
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
            settings: Settings {
                from: None,
                to: 1,
                second: 0,
                updates: false,
                target: Target::Google,
                theme: Theme::Default,
            },
            selecting: false,
            action: Action::Translate,
            press: None,
            path: Vec::new(),
            editor: Editor::default(),
            position: POINT { x: 100, y: 100 },
            start: Instant::now(),
            request: 0,
            active: Arc::new(AtomicUsize::new(0)),
            tx,
            rx,
        };
        assert!(tray::notify(h, app.icon, NIM_ADD, ""));
        memory();
        for turn in 0..2 {
            let crop = sample("Good morning", false);
            let now = Instant::now();
            app.select(Action::Translate);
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
            let translated = view::value(h, 1);
            assert!(!translated.is_empty());
            app.chord();
            assert!(view::showing());
            if turn == 0 {
                app.copy_result(true);
            } else {
                app.chord();
            }
            assert!(!view::showing());
            TEST_COPY.with(|v| {
                assert_eq!(
                    *v.borrow(),
                    if turn == 0 {
                        translated
                    } else {
                        "Good morning".into()
                    }
                )
            });
        }
        // A populated Alt+T result should start translation right away.
        app.event(Event::Selection("Improved detection".into()));
        assert_eq!(view::value(h, 0), "Improved detection");
        assert!(app.editor.busy);
        let (id, event) = app
            .rx
            .recv_timeout(std::time::Duration::from_secs(15))
            .unwrap();
        assert_eq!(id, app.request);
        app.event(event);
        assert!(!view::value(h, 1).is_empty());
        app.hide();

        app.event(Event::Selection(String::new()));
        assert!(view::showing());
        let bottom = view::field(h, 1);
        assert!(!bottom.is_null());
        assert_eq!(GetFocus(), bottom);
        for c in "Доброе утро".encode_utf16() {
            SendMessageW(bottom, WM_CHAR, c as usize, 0);
        }
        let mut edit: MSG = zeroed();
        let mut count = 0;
        while PeekMessageW(&mut edit, h, EDITED, EDITED, PM_REMOVE) != 0 {
            assert_eq!(edit.wParam, 1);
            count += 1;
            app.changed(edit.wParam, false);
        }
        assert!(count > 0);
        assert_eq!(app.editor.input, 1);
        assert_eq!(view::value(h, 1), "Доброе утро");
        app.translate();
        let (id, ev) = app
            .rx
            .recv_timeout(std::time::Duration::from_secs(15))
            .unwrap();
        assert_eq!(id, app.request);
        app.event(ev);
        let en = view::value(h, 0);
        assert!(en.to_lowercase().contains("morning"), "{en}");
        app.chord();
        app.chord();
        TEST_COPY.with(|v| assert_eq!(*v.borrow(), "Доброе утро"));
        assert!(!view::showing());
        for (input, text, source, target) in [(1, "Good morning", 0, 1), (0, "Доброе утро", 1, 0)]
        {
            app.event(Event::Selection(String::new()));
            let field = view::field(h, input);
            SetFocus(field);
            for c in text.encode_utf16() {
                SendMessageW(field, WM_CHAR, c as usize, 0);
            }
            while PeekMessageW(&mut edit, h, EDITED, EDITED, PM_REMOVE) != 0 {
                app.changed(edit.wParam, false);
            }
            assert_eq!(app.editor.input, input);
            app.translate();
            let (id, event) = app
                .rx
                .recv_timeout(std::time::Duration::from_secs(15))
                .unwrap();
            assert_eq!(id, app.request);
            app.event(event);
            assert_eq!(app.editor.detected, Some(source));
            assert_eq!(app.editor.resolved, Some(target));
            assert!(!view::value(h, 1 - input).is_empty());
            app.hide();
        }
        for i in 0..12 {
            app.command(2);
            app.hide(); // capture completed, OCR returns asynchronously
            let text = format!("Copy {i} • проверка");
            if i == 5 {
                let (held, ready) = mpsc::channel();
                let (release, done) = mpsc::channel();
                let other = std::thread::spawn(move || {
                    assert_ne!(OpenClipboard(null_mut()), 0);
                    held.send(()).unwrap();
                    let _ = done.recv_timeout(std::time::Duration::from_secs(1));
                    CloseClipboard();
                });
                ready.recv().unwrap();
                app.event(Event::Read(Ok(text.clone())));
                assert!(app.editor.retry.is_some());
                release.send(()).unwrap();
                other.join().unwrap();
                app.retry_copy();
            } else {
                app.event(Event::Read(Ok(text.clone())));
            }
            assert!(app.editor.notice.is_some());
            assert!(!view::showing() && view::field(h, 0).is_null());
            assert_ne!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE, 0);
            assert_ne!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT, 0);
            assert!(!app.editor.busy);
            TEST_COPY.with(|v| assert_eq!(*v.borrow(), text));
        }
        let mut rect = zeroed();
        GetWindowRect(h, &mut rect);
        app.editor.notice.as_mut().unwrap().start -= std::time::Duration::from_millis(620);
        app.animate_notice();
        let mut moved = zeroed();
        GetWindowRect(h, &mut moved);
        assert!(moved.top < rect.top);
        let mut alpha = 0;
        assert_ne!(
            GetLayeredWindowAttributes(h, null_mut(), &mut alpha, null_mut()),
            0
        );
        assert!(alpha < 250 && alpha > 0);
        app.editor.notice.as_mut().unwrap().start -= std::time::Duration::from_secs(1);
        app.animate_notice();
        assert_eq!(IsWindowVisible(h), 0);
        assert_eq!(
            GetWindowLongW(h, GWL_EXSTYLE) as u32 & (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE),
            0
        );
        app.event(Event::Read(Err("No words touched.")));
        assert!(app.editor.notice.is_some());
        assert!(!view::showing() && view::field(h, 0).is_null());
        app.command(8);
        assert!(view::showing() && !view::field(h, 1).is_null());
        // The browser launcher is replaced by a URL recorder in tests.
        view::set(h, 1, "original");
        view::set(h, 0, "other phrase");
        SetFocus(view::field(h, 0));
        SendMessageW(view::field(h, 0), 177, 6, 12);
        app.search_or_select(&app.card_query());
        assert!(!view::showing());
        app.command(8);
        view::set(h, 1, "original");
        view::set(h, 0, "translation");
        app.search_or_select(&app.card_query());
        app.action = Action::Search;
        app.press = Some(Press::new(GetForegroundWindow(), None));
        app.event(Event::SearchText("C++ & Rust".into()));
        TEST_SEARCH.with(|v| assert_eq!(v.borrow().len(), 2));
        let center = POINT { x: 350, y: 350 };
        app.update_search(false, center);
        let hold = |app: &mut App, text: &str| {
            let mut held = Press::new(GetForegroundWindow(), Some(text.into()));
            held.started -= std::time::Duration::from_millis(1200);
            app.press = Some(held);
            app.update_search(true, center);
            let wheel = app.press.as_ref().unwrap().wheel.as_ref().unwrap();
            assert_eq!(wheel.selected, app.settings.target);
        };
        hold(&mut app, "cancelled");
        app.update_search(true, POINT { x: 200, y: 350 });
        assert_eq!(
            app.press.as_ref().unwrap().wheel.as_ref().unwrap().selected,
            Target::ChatGPT
        );
        app.cancel_press();
        assert_eq!(app.settings.target, Target::Google);
        hold(&mut app, "selected text");
        app.update_search(true, POINT { x: 500, y: 350 });
        assert_eq!(
            app.press.as_ref().unwrap().wheel.as_ref().unwrap().selected,
            Target::YouTube
        );
        TEST_SEARCH.with(|v| assert_eq!(v.borrow().len(), 3));
        assert_eq!(app.settings.target, Target::Google);
        app.update_search(false, POINT { x: 350, y: 500 });
        assert!(app.press.is_none());
        assert_eq!(app.settings.target, Target::Claude);
        assert_eq!(Settings::load().target, Target::Claude);
        hold(&mut app, "");
        app.update_search(false, POINT { x: 500, y: 350 });
        assert_eq!(Settings::load().target, Target::YouTube);
        std::fs::remove_file(tray::path().unwrap()).unwrap();
        assert!(!app.selecting && !view::showing());
        TEST_SEARCH.with(|v| assert_eq!(v.borrow().len(), 3));
        app.search_or_select("");
        assert!(app.selecting && app.action == Action::Search);
        app.hide();
        app.event(Event::Read(Ok("slide\ntext".into())));
        assert!(!view::showing() && !app.editor.busy);
        app.command(SEARCH_SCREEN);
        assert!(app.selecting);
        app.hide();
        app.event(Event::Read(Err("No words touched.")));
        assert!(app.editor.notice.is_some());
        app.hide();
        app.event(Event::Cancelled);
        TEST_SEARCH.with(|v| {
            assert_eq!(
                v.borrow().as_slice(),
                [
                    "https://www.google.com/search?q=phrase",
                    "https://www.google.com/search?q=original",
                    "https://www.google.com/search?q=C%2B%2B%20%26%20Rust",
                    "https://www.youtube.com/results?search_query=slide%20text"
                ]
            )
        });
        app.command(TYPE_SEARCH);
        assert!(view::typing_search());
        assert_eq!(GetFocus(), view::field(h, 0));
        assert!(view::field(h, 1).is_null());
        app.submit_query();
        assert!(view::typing_search() && !app.selecting);
        view::set(h, 0, "C++ & Rust");
        app.command(TYPE_SEARCH);
        app.switch_destination(false);
        assert_eq!(app.settings.target, Target::ChatGPT);
        app.switch_destination(true);
        assert_eq!(app.settings.target, Target::YouTube);
        hold(&mut app, "");
        app.update_search(false, POINT { x: 350, y: 500 });
        assert_eq!(Settings::load().target, Target::Claude);
        assert_eq!(view::value(h, 0), "C++ & Rust");
        TEST_SEARCH.with(|v| assert_eq!(v.borrow().len(), 4));
        app.submit_query();
        assert!(!view::showing());
        TEST_SEARCH.with(|v| {
            assert_eq!(
                v.borrow()[4],
                "https://claude.ai/new?q=C%2B%2B%20%26%20Rust"
            )
        });
        std::fs::remove_file(tray::path().unwrap()).unwrap();
        TEST_COPY.with(|v| assert_eq!(*v.borrow(), "Copy 11 • проверка"));
        app.command(8);
        assert!(view::showing() && app.action == Action::Translate);
        app.hide();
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

#[test]
#[ignore = "requires the ten OCR packs"]
fn packs_all() {
    let mut good = 0;
    for (id, text) in [
        "Good morning",
        "Доброе утро",
        "Қайырлы таң",
        "Дякую за допомогу",
        "おはようございます",
        "早上好",
        "Bonjour le monde",
        "Guten Morgen",
        "Buenos días",
        "안녕하세요",
    ]
    .iter()
    .enumerate()
    {
        let mut crop = unsafe { sample(text, false) };
        crop.stroke.path = vec![(121., 70.), (358., 69.), (600., 72.)];
        let start = Instant::now();
        let result = packs::read(&crop, id);
        println!("{text}: {result:?} {:?}", start.elapsed());
        memory();
        if result.is_some_and(|(s, _)| s.replace(' ', "") == text.replace(' ', "")) {
            good += 1
        }
        let _ap = ocr::Apartment::open().unwrap();
        let auto = ocr::recognize(crop, None).unwrap();
        println!("Auto: {auto}");
        assert_eq!(auto.replace(' ', ""), text.replace(' ', ""));
    }
    println!("{good}/10 exact");
    assert_eq!(good, 10);
}

#[test]
fn directions() {
    let mut s = Settings::parse("auto ru");
    assert_eq!((s.to, s.second), (1, 0));
    assert!(s.updates);
    assert!(!Settings::parse("auto ru en manual").updates);
    s.choose(200);
    assert_eq!((s.to, s.second), (0, 1));
    s.choose(302);
    assert_eq!((s.to, s.second), (0, 2));
    s.choose(202);
    assert_eq!((s.to, s.second), (2, 0));
    let other = Settings::parse("auto de fr");
    assert_eq!((other.to, other.second), (7, 6));
}

#[test]
#[ignore = "requires Windows English OCR"]
fn curve_on_image() {
    let _ap = ocr::Apartment::open().unwrap();
    let mut crop = unsafe { sample("Hello world again", false) };
    // Cross the first word and second word, bend below the third, and
    // retrace part of the line. Its bounding rectangle contains all three.
    crop.stroke = stroke::Stroke {
        path: vec![
            (131., 72.),
            (210., 61.),
            (274., 75.),
            (285., 114.),
            (392., 108.),
            (287., 110.),
            (278., 72.),
        ],
        radius: 3.,
    };
    assert_eq!(ocr::recognize(crop, Some(0)).unwrap(), "Hello world");
}

#[test]
#[ignore = "uses MyMemory for language direction checks"]
fn language_pair() {
    for (input, primary, second, expected) in [
        ("Доброе утро", 1, 0, 0),
        ("Good morning", 1, 0, 1),
        ("Доброе утро", 1, 7, 7),
        ("Good morning", 0, 1, 1),
        ("Bonjour tout le monde", 1, 0, 1),
        ("Buenos días", 8, 0, 0),
    ] {
        let (out, to) = translate::route(input, None, None, primary, second).unwrap();
        println!("{input} -> {} {}", LANG[to].0, out.text);
        assert_eq!(to, expected);
        assert_ne!(out.text, input);
    }
    let (out, to) = translate::route("Good morning", None, Some(7), 1, 0).unwrap();
    assert_eq!(to, 7);
    assert!(!out.text.is_empty());
}

#[test]
#[ignore = "requires English Windows OCR"]
fn dark_stroke() {
    let _ap = ocr::Apartment::open().unwrap();
    let mut crop = unsafe { sample("We can sweep across words, then stop", false) };
    for pixel in crop.pixels.chunks_exact_mut(4) {
        let intensity = 227 - (pixel[0] as u32 * 203 / 255) as u8;
        pixel[..3].fill(intensity);
    }
    crop.stroke = stroke::Stroke {
        path: vec![
            (195., 72.),
            (342., 71.),
            (363., 25.),
            (407., 18.),
            (502., 70.),
            (570., 70.),
            (442., 64.),
            (382., 71.),
        ],
        radius: 4.,
    };
    let result = ocr::recognize(crop, Some(0)).unwrap();
    assert_eq!(result, "can sweep across words,");
}

#[test]
#[ignore = "requires Windows English and Russian OCR and local models"]
fn uppercase_headlines() {
    let _ap = ocr::Apartment::open().unwrap();
    for text in ["BEST OF 2025", "ЛУЧШЕЕ ЗА 2025 ГОД", "SUMMER 2025"] {
        let mut crop = unsafe { sample(text, false) };
        for px in crop.pixels.chunks_exact_mut(4) {
            for v in &mut px[..3] {
                *v = 255 - *v;
            }
        }
        assert_eq!(ocr::recognize(crop, None).as_deref(), Ok(text));
    }
}

#[test]
fn google_search_query() {
    assert_eq!(Target::Google.url("  요트 \n  тест &q=1#?%  ").unwrap(),
        "https://www.google.com/search?q=%EC%9A%94%ED%8A%B8%20%D1%82%D0%B5%D1%81%D1%82%20%26q%3D1%23%3F%25");
    assert!(Target::Google.url(" \t\n").is_err());
    assert!(Target::Google.url(&"a".repeat(501)).is_err());
    assert!(Target::Google.url(&"字".repeat(250)).is_err());
}

#[test]
#[ignore = "requires Windows English OCR"]
fn blue_link_on_dark_background() {
    let _ap = ocr::Apartment::open().unwrap();
    for click in [true, false] {
        let mut crop = unsafe { sample("GitHub.", click) };
        let width = crop.w as usize;
        let end = crop
            .pixels
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, p)| p[0] < 128)
            .map(|(i, _)| i % width)
            .max()
            .unwrap();
        for (i, p) in crop.pixels.chunks_exact_mut(4).enumerate() {
            let x = i % width;
            let ink = if x + 5 < end {
                [255, 156, 51]
            } else {
                [217; 3]
            };
            let coverage = 255 - u32::from(p[0]);
            for channel in 0..3 {
                p[channel] = (24 + (ink[channel] - 24) * coverage / 255) as u8;
            }
            // Nearby light UI content also contributes to the screen histogram.
            if (460..570).contains(&x) && (22..28).contains(&(i / width)) {
                p[..3].fill(220);
            }
        }
        if !click {
            crop.stroke.path = vec![(125., 72.), (end as f32, 74.)];
        }
        assert_eq!(ocr::recognize(crop, None).as_deref(), Ok("GitHub."));
    }
}
