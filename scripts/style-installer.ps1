param(
    [Parameter(Mandatory)][string]$GeneratedScript,
    [Parameter(Mandatory)][string]$Destination,
    [string]$Compiler = "$env:LOCALAPPDATA\tauri\NSIS\Bin\makensis.exe"
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$scriptPath = (Resolve-Path -LiteralPath $GeneratedScript).Path
$directory = Split-Path -Parent $scriptPath
$project = Split-Path -Parent $PSScriptRoot
$logoFile = Join-Path $project 'public\idlestrap.png'
$installerIcon = Join-Path $project 'src-tauri\icons\icon.ico'
$sideImage = Join-Path $directory 'idlestrap-sidebar.bmp'
$headImage = Join-Path $directory 'idlestrap-header.bmp'
$brandedScript = Join-Path $directory 'installer-branded.nsi'
$brandedExe = Join-Path $directory 'idlestrap-branded.exe'

function Paint-Art([string]$Path, [int]$Width, [int]$Height, [bool]$Sidebar) {
    $image = [Drawing.Bitmap]::new($Width, $Height, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $canvas = [Drawing.Graphics]::FromImage($image)
    $background = [Drawing.ColorTranslator]::FromHtml('#111814')
    $accent = [Drawing.ColorTranslator]::FromHtml('#ebcc91')
    $white = [Drawing.ColorTranslator]::FromHtml('#f4f0e8')
    $canvas.SmoothingMode = 'AntiAlias'
    $canvas.InterpolationMode = 'HighQualityBicubic'
    $canvas.TextRenderingHint = 'AntiAliasGridFit'
    $canvas.Clear($background)

    $ring = [Drawing.Pen]::new([Drawing.Color]::FromArgb(42, $accent), 1)
    $foreground = [Drawing.SolidBrush]::new($white)
    $highlight = [Drawing.SolidBrush]::new($accent)
    $logo = [Drawing.Image]::FromFile($logoFile)
    $wordmark = [Drawing.Font]::new('Segoe UI', $(if ($Sidebar) { 21 } else { 13 }), 'Bold', 'Pixel')
    $rule = [Drawing.Pen]::new([Drawing.Color]::FromArgb(150, $accent), 1)

    try {
        if ($Sidebar) {
            $gradient = [Drawing.Drawing2D.LinearGradientBrush]::new(
                [Drawing.Rectangle]::new(0, 0, $Width, $Height),
                [Drawing.ColorTranslator]::FromHtml('#323024'), $background, 125
            )
            try { $canvas.FillRectangle($gradient, 0, 0, $Width, $Height) }
            finally { $gradient.Dispose() }

            for ($radius = 19; $radius -le 278; $radius += 17) {
                $canvas.DrawEllipse($ring, 133 - $radius, 31 - $radius, 2 * $radius, 2 * $radius)
            }
            $canvas.FillRectangle($highlight, 20, 24, 25, 2)
            $canvas.DrawImage($logo, 40, 96, 84, 84)
            $widthOfName = $canvas.MeasureString('IdleStrap', $wordmark).Width
            $canvas.DrawString('IdleStrap', $wordmark, $foreground, ($Width - $widthOfName) / 2, 185)
            $canvas.DrawLine($rule, 20, 273, 144, 273)
            $caption = [Drawing.Font]::new('Segoe UI', 11, 'Regular', 'Pixel')
            try { $canvas.DrawString('Windows 64 bits', $caption, $foreground, 20, 281) }
            finally { $caption.Dispose() }
        } else {
            for ($radius = 13; $radius -le 60; $radius += 11) {
                $canvas.DrawEllipse($ring, 150 - $radius, 3 - $radius, 2 * $radius, 2 * $radius)
            }
            $canvas.DrawImage($logo, 24, 10, 36, 36)
            $canvas.DrawString('IdleStrap', $wordmark, $foreground, 65, 18)
        }
        $image.Save($Path, [Drawing.Imaging.ImageFormat]::Bmp)
    } finally {
        foreach ($resource in @($logo, $ring, $rule, $foreground, $highlight, $wordmark, $canvas, $image)) {
            $resource.Dispose()
        }
    }
}

Paint-Art $sideImage 164 314 $true
Paint-Art $headImage 150 57 $false

$original = [IO.File]::ReadAllText($scriptPath).Replace("`r`n", "`n")
$theme = @'
!define MUI_BGCOLOR "111814"
!define MUI_TEXTCOLOR "F4F0E8"
!define MUI_HEADERIMAGE_RIGHT
!define MUI_INSTFILESPAGE_COLORS "EBCD96 141C17"
!define MUI_INSTFILESPAGE_PROGRESSBAR "colored"
'@
$welcome = @'
!define MUI_WELCOMEPAGE_TITLE "Instalar o IdleStrap"
!define MUI_WELCOMEPAGE_TEXT "Gerencie suas contas e sessões do Roblox em um só lugar.$\r$\n$\r$\nEscolha a pasta do aplicativo na próxima etapa. Se o Microsoft Edge WebView2 estiver ausente, o assistente vai baixá-lo antes de instalar.$\r$\n$\r$\nEste pacote contém o aplicativo. Suas contas são adicionadas depois que você abrir o IdleStrap."
!insertmacro MUI_PAGE_WELCOME
'@
$progress = @'
!define MUI_PAGE_HEADER_TEXT "Instalando o IdleStrap"
!define MUI_PAGE_HEADER_SUBTEXT "Acompanhe a preparação do aplicativo."
!insertmacro MUI_PAGE_INSTFILES
'@
$finish = @'
!define MUI_FINISHPAGE_TITLE "IdleStrap pronto para abrir"
!define MUI_FINISHPAGE_TEXT "A instalação foi concluída. Abra o IdleStrap agora ou encontre o aplicativo no menu Iniciar."
!define MUI_FINISHPAGE_RUN_TEXT "Abrir o IdleStrap"
!insertmacro MUI_PAGE_FINISH
'@

$replacements = [ordered]@{
    '!define INSTALLERICON ""' = ('!define INSTALLERICON "' + $installerIcon + '"')
    '!define UNINSTALLERICON ""' = ('!define UNINSTALLERICON "' + $installerIcon + '"')
    '!define SIDEBARIMAGE ""' = ('!define SIDEBARIMAGE "' + $sideImage + '"')
    '!define HEADERIMAGE ""' = ('!define HEADERIMAGE "' + $headImage + '"')
    '!define OUTFILE "nsis-output.exe"' = '!define OUTFILE "idlestrap-branded.exe"'
    'BrandingText "${COPYRIGHT}"' = 'BrandingText "IdleStrap ${VERSION}"'
    '; Installer icon' = ($theme + "`n`n; Installer icon")
    '!insertmacro MUI_PAGE_WELCOME' = $welcome
    '!insertmacro MUI_PAGE_INSTFILES' = $progress
    '!insertmacro MUI_PAGE_FINISH' = $finish
}
foreach ($item in $replacements.GetEnumerator()) {
    if (!$original.Contains($item.Key)) { throw "A etapa esperada do modelo NSIS mudou ($($item.Key))." }
    $original = $original.Replace($item.Key, $item.Value)
}
[IO.File]::WriteAllText($brandedScript, $original, [Text.UTF8Encoding]::new($true))

Push-Location -LiteralPath $directory
try {
    & $Compiler /V3 $brandedScript
    if ($LASTEXITCODE -ne 0) { throw "O compilador NSIS falhou ($LASTEXITCODE)." }
    Copy-Item -LiteralPath $brandedExe -Destination $Destination
} finally {
    Pop-Location
}
