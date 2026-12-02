# Windows 앱을 빌드해 MSIX 로 묶는다. 매니페스트 버전은 Cargo.toml 의 버전으로 채운다.
# 배포는 Microsoft Store 로 한다. 스토어에는 서명 없는 MSIX 를 올리면 스토어가 서명한다.
# -Sign 은 스토어 밖에서 시험 설치할 때만 쓴다. 서명 없는 MSIX 는 직접 설치되지 않는다.
#
# 스토어 제출 빌드는 Partner Center > 제품 ID 의 값을 넘긴다. 비우면 매니페스트의 개발용 값을 쓴다.
#   ./scripts/build-windows.ps1 -IdentityName "12345Name.noti-bridge" -Publisher "CN=XXXXXXXX-..." -PublisherDisplayName "이름"
# 같은 값을 환경 변수 NOTIBRIDGE_MSIX_NAME, NOTIBRIDGE_MSIX_PUBLISHER, NOTIBRIDGE_MSIX_PUBLISHER_DISPLAY 로 줄 수도 있다(CI 용).
param(
    [switch]$Sign,
    [string]$CertPath = "windows\msix\noti-bridge-dev.pfx",
    [string]$CertPassword = "",
    [string]$IdentityName = $env:NOTIBRIDGE_MSIX_NAME,
    [string]$Publisher = $env:NOTIBRIDGE_MSIX_PUBLISHER,
    [string]$PublisherDisplayName = $env:NOTIBRIDGE_MSIX_PUBLISHER_DISPLAY
)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

# 버전의 기준은 Cargo.toml 의 [workspace.package] 다. MSIX 는 숫자 네 자리만 받으므로 끝에 .0 을 붙인다.
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "MSIX 에 쓸 수 없는 버전입니다: $version" }
$tauriVersion = (Get-Content windows\src-tauri\tauri.conf.json -Raw -Encoding UTF8 | ConvertFrom-Json).version
if ($tauriVersion -ne $version) { throw "tauri.conf.json 버전($tauriVersion)이 Cargo.toml 버전($version)과 다릅니다" }

npm --prefix shared/desktop-ui ci
if ($LASTEXITCODE -ne 0) { throw "npm ci 실패" }
npm --prefix shared/desktop-ui run build
if ($LASTEXITCODE -ne 0) { throw "UI 빌드 실패" }
cargo build --release -p noti-bridge-windows
if ($LASTEXITCODE -ne 0) { throw "cargo build 실패" }

$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object FullName | Select-Object -Last 1
if (-not $kit) { throw "Windows SDK 의 makeappx.exe 를 찾지 못했습니다" }

$layout = "target\msix-layout"
Remove-Item $layout -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $layout | Out-Null
Copy-Item "target\release\noti-bridge.exe" $layout
Copy-Item "windows\msix\*" $layout -Include *.xml, *.png
Copy-Item "windows\msix\Strings" $layout -Recurse

$manifestPath = (Resolve-Path (Join-Path $layout "AppxManifest.xml")).Path
$manifest = New-Object System.Xml.XmlDocument
$manifest.PreserveWhitespace = $true
$manifest.Load($manifestPath)
$manifest.Package.Identity.Version = "$version.0"
if ($IdentityName) { $manifest.Package.Identity.Name = $IdentityName }
if ($Publisher) {
    if ($Publisher -notmatch '^CN=') { throw "Publisher 는 CN= 으로 시작해야 합니다: $Publisher" }
    $manifest.Package.Identity.Publisher = $Publisher
}
if ($PublisherDisplayName) { $manifest.Package.Properties.PublisherDisplayName = $PublisherDisplayName }
$manifest.Save($manifestPath)
Write-Host "MSIX: $($manifest.Package.Identity.Name) / $($manifest.Package.Identity.Publisher) / $version.0"

# 크기·배율별 로고와 언어별 문구(Strings/*/Resources.resw)를 resources.pri 로 색인한다.
# 이 파일이 있어야 작업 표시줄·시작 메뉴가 Square44x44Logo.targetsize-*.png 같은 변형을, 설명이 언어별 문구를 고른다.
$makepri = Join-Path $kit.DirectoryName "makepri.exe"
$priConfig = "target\priconfig.xml"
& $makepri createconfig /cf $priConfig /dq ko-KR_en-US /pv 10.0.0 /o
if ($LASTEXITCODE -ne 0) { throw "makepri createconfig 실패" }
# 기본 설정은 배율·언어별로 PRI 를 나눈다(번들용). 단일 MSIX 에서는 나뉜 PRI 를 읽지 않으므로 하나로 만든다.
$pri = New-Object System.Xml.XmlDocument
$pri.Load((Resolve-Path $priConfig).Path)
$packaging = $pri.SelectSingleNode("/resources/packaging")
if ($packaging) { [void]$pri.DocumentElement.RemoveChild($packaging) }
$pri.Save((Resolve-Path $priConfig).Path)
& $makepri new /pr $layout /cf $priConfig /mn $manifestPath /of (Join-Path $layout "resources.pri") /o
if ($LASTEXITCODE -ne 0) { throw "makepri new 실패" }

$output = "target\noti-bridge.msix"
& $kit.FullName pack /o /d $layout /p $output
if ($LASTEXITCODE -ne 0) { throw "makeappx 실패" }

if ($Sign) {
    $signtool = Join-Path $kit.DirectoryName "signtool.exe"
    & $signtool sign /fd SHA256 /f $CertPath /p $CertPassword $output
    if ($LASTEXITCODE -ne 0) { throw "서명 실패" }
}
Write-Host "완료: $output"
