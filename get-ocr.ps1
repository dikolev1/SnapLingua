# Fetch the optional x64 OCR runtime, its models and license notices.
param([string] $Destination = (Join-Path $PSScriptRoot 'target/release/ocr'))
$ErrorActionPreference='Stop'
$target = (New-Item -ItemType Directory -Force -Path $Destination).FullName
$files = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'ocr-files.json') | ConvertFrom-Json
$models = 'https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/87416418657359cb625c412a48b6e1d6d41c29bd'
$urls = @{
    'tess.zip' = 'https://api.nuget.org/v3-flatcontainer/tesseract/5.2.0/tesseract.5.2.0.nupkg'
    'LEPTONICA.txt' = 'https://raw.githubusercontent.com/DanBloomberg/leptonica/1.82.0/leptonica-license.txt'
    'TESSERACT.txt' = 'https://raw.githubusercontent.com/tesseract-ocr/tesseract/5.2.0/LICENSE'
}
function Test-OcrFile([string]$Path, [string]$Expected) {
    return ((Test-Path -LiteralPath $Path -PathType Leaf) -and
        ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -eq $Expected))
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = Join-Path $target 'tess.zip'
foreach ($entry in $files.PSObject.Properties) {
    $name = $entry.Name
    if ($name.EndsWith('.dll')) { continue }
    $path = Join-Path $target $name
    if (Test-OcrFile $path $entry.Value) { continue }
    $url = if ($urls.ContainsKey($name)) { $urls[$name] } else { "$models/$name" }
    Write-Host "Downloading $name"
    Invoke-WebRequest -Uri $url -OutFile "$path.part" -UseBasicParsing
    if (!(Test-OcrFile "$path.part" $entry.Value)) { throw "Checksum mismatch for $name" }
    Move-Item -Force -LiteralPath "$path.part" -Destination $path
}
$zip = [System.IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach ($name in 'leptonica-1.82.0.dll','tesseract50.dll') {
        $path = Join-Path $target $name
        if (Test-OcrFile $path $files.$name) { continue }
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("x64/$name"),"$path.part",$true)
        if (!(Test-OcrFile "$path.part" $files.$name)) { throw "Checksum mismatch for $name" }
        Move-Item -Force -LiteralPath "$path.part" -Destination $path
    }
} finally { $zip.Dispose() }
Write-Host "OCR files verified in $target. The ZIP is only needed for setup."
