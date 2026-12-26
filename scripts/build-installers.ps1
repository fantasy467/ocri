param(
    [switch]$SkipCargoBuild
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $Root

if (-not $SkipCargoBuild) {
    & cargo build --release -p ocri-app
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$exe = Join-Path $Root "target\release\ocri.exe"
if (-not (Test-Path $exe)) {
    throw "未找到 $exe，请先构建 release 版 ocri.exe，或去掉 -SkipCargoBuild 让脚本自动构建。"
}

# 完整版内置的离线 OCR 引擎包（与软件内按需下载的包完全相同，固定 URL + SHA-256）。
$packs = @(
    @{
        Id = "tesseract"
        Url = "https://github.com/fantasy467/ocri/releases/download/ocr-packs-v1/ocri-ocr-tesseract-v1.zip"
        Sha256 = "ce646b6e32dfc5ad85fbe399ff9b187e7b4ed2e7351523244990e5cb3cd7d9e3"
        Required = @(
            "tesseract.exe",
            "tesseract55.dll",
            "leptonica-1.87.0.dll",
            "tessdata\chi_sim.traineddata",
            "tessdata\eng.traineddata"
        )
    },
    @{
        Id = "rapidocr"
        Url = "https://github.com/fantasy467/ocri/releases/download/ocr-packs-v1/ocri-ocr-rapidocr-v1.zip"
        Sha256 = "2c67a80196275f80438ccc95249a395c82ac961c9206c0fbd3deb9c27427029c"
        Required = @(
            "onnxruntime.dll",
            "models\ch_PP-OCRv5_det_mobile.onnx",
            "models\ch_PP-OCRv5_rec_mobile.onnx",
            "models\ppocrv5_dict.txt"
        )
    }
)

$cacheDir = Join-Path $Root ".ocr-pack-cache"
$bundleRoot = Join-Path $Root "ocr-bundled"
New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
New-Item -ItemType Directory -Force -Path $bundleRoot | Out-Null

foreach ($pack in $packs) {
    $zip = Join-Path $cacheDir ($pack.Id + ".zip")
    $needDownload = $true
    if (Test-Path $zip) {
        $existingHash = (Get-FileHash -Algorithm SHA256 -Path $zip).Hash.ToLowerInvariant()
        if ($existingHash -eq $pack.Sha256) {
            $needDownload = $false
        } else {
            Remove-Item -Force $zip
        }
    }
    if ($needDownload) {
        Write-Host "Downloading $($pack.Id) offline OCR pack..."
        Invoke-WebRequest -Uri $pack.Url -OutFile $zip -UseBasicParsing
        $hash = (Get-FileHash -Algorithm SHA256 -Path $zip).Hash.ToLowerInvariant()
        if ($hash -ne $pack.Sha256) {
            Remove-Item -Force $zip
            throw "离线 OCR 包 $($pack.Id) SHA-256 校验失败：$hash"
        }
    }

    $dest = Join-Path $bundleRoot $pack.Id
    if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    # 离线包使用 ZIP LZMA 压缩，Windows PowerShell 的 Expand-Archive 不支持该算法，
    # 优先用 7-Zip，找不到时回退到系统自带的 bsdtar。
    $sevenZip = @(
        (Join-Path ${env:ProgramFiles} "7-Zip\7z.exe")
    )
    if (${env:ProgramFiles(x86)}) { $sevenZip += (Join-Path ${env:ProgramFiles(x86)} "7-Zip\7z.exe") }
    $sevenZip = $sevenZip | Where-Object { Test-Path $_ } | Select-Object -First 1
    if ($sevenZip) {
        & $sevenZip x $zip "-o$dest" -y | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "解压离线 OCR 包 $($pack.Id) 失败（7-Zip 退出码 $LASTEXITCODE）" }
    } else {
        $tar = Get-Command tar.exe -ErrorAction SilentlyContinue
        if (-not $tar) { throw "找不到 7z.exe 或 tar.exe，无法解压离线 OCR 包" }
        & $tar.Source -xf $zip -C $dest
        if ($LASTEXITCODE -ne 0) { throw "解压离线 OCR 包 $($pack.Id) 失败（tar 退出码 $LASTEXITCODE）" }
    }
    foreach ($rel in $pack.Required) {
        if (-not (Test-Path (Join-Path $dest $rel))) {
            throw "离线 OCR 包 $($pack.Id) 缺少必要文件：$rel"
        }
    }
    Write-Host "Prepared OCR pack: $dest"
}

$nsisCandidates = @()
if (${env:ProgramFiles(x86)}) { $nsisCandidates += (Join-Path ${env:ProgramFiles(x86)} "NSIS\makensis.exe") }
if ($env:ProgramFiles) { $nsisCandidates += (Join-Path $env:ProgramFiles "NSIS\makensis.exe") }
$nsis = $nsisCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $nsis) {
    throw "找不到 makensis.exe，请先安装 NSIS 3（例如 choco install nsis -y）。"
}
Write-Host "Using NSIS: $nsis"

& $nsis "installer\ocri.nsi"
if ($LASTEXITCODE -ne 0) { throw "精简版安装包构建失败" }

& $nsis /DFULL_EDITION "installer\ocri.nsi"
if ($LASTEXITCODE -ne 0) { throw "完整版安装包构建失败" }

$lite = Get-Item (Join-Path $Root "Ocri-Setup-Lite.exe")
$full = Get-Item (Join-Path $Root "Ocri-Setup-Full.exe")
Write-Host ("BUILT {0} {1} bytes" -f $lite.Name, $lite.Length)
Write-Host ("BUILT {0} {1} bytes" -f $full.Name, $full.Length)
if ($full.Length -le ($lite.Length + 20MB)) {
    throw "完整版安装包体积异常（$($full.Length) bytes），可能没有把离线 OCR 引擎打进安装包。"
}
