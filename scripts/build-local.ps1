param(
    [ValidateSet('test', 'test-online', 'build', 'dev-build', 'bundle', 'check')][string]$Action = 'build',
    [string]$ToolchainRoot
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
if ($ToolchainRoot) {
    $toolchain = (Resolve-Path -LiteralPath $ToolchainRoot).Path
    $env:RUSTUP_HOME = Join-Path $toolchain 'rustup'
    $env:CARGO_HOME = Join-Path $toolchain 'cargo'
    $env:CARGO_TARGET_DIR = Join-Path $toolchain 'target'
    $env:PATH = "$(Join-Path $env:CARGO_HOME 'bin');$toolchain;${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.0.26100.0\x64;$env:PATH"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = Join-Path $toolchain 'lld-link.exe'
    $compiler = Get-ChildItem (Join-Path $toolchain 'compiler') -Recurse -Filter cl.exe | Select-Object -First 1
    if ($compiler) {
        $env:PATH = "$($compiler.DirectoryName);$env:PATH"
        $env:CC = $compiler.FullName
        $env:CXX = $compiler.FullName
    }
    $env:INCLUDE = "$(Join-Path $toolchain 'msvc\crt\include');$(Join-Path $toolchain 'msvc\sdk\include\um');$(Join-Path $toolchain 'msvc\sdk\include\shared');$(Join-Path $toolchain 'msvc\sdk\include\ucrt');$(Join-Path $toolchain 'msvc\sdk\include\winrt')"
    $env:LIB = "$(Join-Path $toolchain 'msvc\crt\lib\x86_64');$(Join-Path $toolchain 'msvc\sdk\lib\um\x86_64');$(Join-Path $toolchain 'msvc\sdk\lib\ucrt\x86_64')"
}
Push-Location $project
try {
    if ($Action -eq 'bundle') {
        pnpm tauri build --ci
        exit $LASTEXITCODE
    }
    if ($Action -eq 'build') {
        pnpm build
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        cargo build --manifest-path src-tauri/Cargo.toml --release --features custom-protocol
    } elseif ($Action -eq 'dev-build') {
        cargo build --manifest-path src-tauri/Cargo.toml
    } elseif ($Action -eq 'test-online') {
        cargo test --manifest-path src-tauri/Cargo.toml -- --ignored
    } elseif ($Action -eq 'check') {
        cargo check --manifest-path src-tauri/Cargo.toml
    } else {
        pnpm test
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        cargo test --manifest-path src-tauri/Cargo.toml
    }
    exit $LASTEXITCODE
} finally { Pop-Location }
