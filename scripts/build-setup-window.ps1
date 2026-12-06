param(
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$StagingDirectory,
    [Parameter(Mandatory)][string]$Destination,
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory)][string]$Linker,
    [Parameter(Mandatory)][string]$ResourceCompiler,
    [switch]$RenderPreview
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$packagePath = (Resolve-Path -LiteralPath $Package).Path
$packageVersion = (Get-Item -LiteralPath $packagePath).VersionInfo.ProductVersion
if ($packageVersion -notmatch '^(?<major>\d+)\.(?<minor>\d+)\.(?<patch>\d+)(?:\.0)?$') {
    throw "O instalador interno tem uma versão inválida ($packageVersion)."
}
$parts = @($Matches.major, $Matches.minor, $Matches.patch)
$displayVersion = $parts -join '.'
$resourceVersion = ($parts + '0') -join ','
$outputPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
New-Item -ItemType Directory -Path $StagingDirectory -Force | Out-Null
$stage = (Resolve-Path -LiteralPath $StagingDirectory).Path
Copy-Item -LiteralPath $packagePath -Destination (Join-Path $stage 'payload.exe')
Copy-Item -LiteralPath (Join-Path $project 'public/idlestrap.png') -Destination (Join-Path $stage 'logo.png')
Copy-Item -LiteralPath (Join-Path $project 'src-tauri/icons/icon.ico') -Destination (Join-Path $stage 'icon.ico')
('#define IDLESTRAP_SETUP_VERSION L"' + $displayVersion + '"') |
    Set-Content -LiteralPath (Join-Path $stage 'setup-version.h') -Encoding ascii

@'
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>
'@ | Set-Content -LiteralPath (Join-Path $stage 'setup.manifest') -Encoding ascii

@"
1 ICON "icon.ico"
1 24 "setup.manifest"
101 RCDATA "payload.exe"
102 RCDATA "logo.png"
LANGUAGE 0x09, 0x01
1 VERSIONINFO
FILEVERSION $resourceVersion
PRODUCTVERSION $resourceVersion
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "ProductName", "IdleStrap"
      VALUE "FileDescription", "IdleStrap Setup"
      VALUE "FileVersion", "$displayVersion"
      VALUE "ProductVersion", "$displayVersion"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"@ | Set-Content -LiteralPath (Join-Path $stage 'setup.rc') -Encoding ascii

Push-Location -LiteralPath $stage
try {
    & $ResourceCompiler /nologo /fo setup.res setup.rc
    if ($LASTEXITCODE -ne 0) { throw "Falha ao preparar os recursos ($LASTEXITCODE)." }
    $previewFlag = @(if ($RenderPreview) { '/DIDLESTRAP_ART_PREVIEW' })
    & $Compiler /nologo /c /O2 /MT /EHsc /std:c++17 /utf-8 /DUNICODE /D_UNICODE /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 /Fo:setup.obj /I $stage @previewFlag (Join-Path $PSScriptRoot 'setup-window.cpp')
    if ($LASTEXITCODE -ne 0) { throw "Falha ao compilar a janela ($LASTEXITCODE)." }
    & $Linker -flavor link /nologo /machine:x64 /subsystem:windows /out:setup.exe setup.obj setup.res user32.lib gdi32.lib gdiplus.lib ole32.lib
    if ($LASTEXITCODE -ne 0) { throw "Falha ao vincular a janela ($LASTEXITCODE)." }
    Copy-Item -LiteralPath setup.exe -Destination $outputPath
} finally {
    Pop-Location
}
