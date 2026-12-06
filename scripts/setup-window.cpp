#include <windows.h>
#include <windowsx.h>
#include <objidl.h>
#include <gdiplus.h>
#include <shellapi.h>
#include <cmath>
#include <string>
#include "setup-version.h"

using namespace Gdiplus;

namespace {
constexpr int width = 740, height = 442;
constexpr int nextId = 1001, backId = 1002, closeId = 1003;
constexpr int packageId = 101, logoId = 102;
constexpr int actionWidth = 142, actionHeight = 42, actionY = 372;
constexpr int secondaryX = 404, primaryX = 558;
constexpr UINT_PTR installTimer = 1, sonarTimer = 2;
const Color ink(244, 240, 232), muted(183, 192, 183), gold(235, 204, 145);
const Color border(57, 69, 60), background(16, 23, 20), green(145, 211, 177);

enum class Stage { Welcome, Confirm, Installing, Success, Failed };
Stage stage = Stage::Welcome;
HWND primary, secondary, closeButton;
HINSTANCE module;
UINT dpi = 96;
HANDLE installer;
std::wstring tempFile;
std::wstring failure;
IStream* logoStream;
Bitmap* logo;
bool animationsEnabled = true;

int pixels(int value) { return MulDiv(value, dpi, 96); }

void roundedPath(GraphicsPath& path, RectF rect, float radius) {
    const auto d = radius * 2;
    path.AddArc(rect.X, rect.Y, d, d, 180, 90);
    path.AddArc(rect.GetRight() - d, rect.Y, d, d, 270, 90);
    path.AddArc(rect.GetRight() - d, rect.GetBottom() - d, d, d, 0, 90);
    path.AddArc(rect.X, rect.GetBottom() - d, d, d, 90, 90);
    path.CloseFigure();
}

void box(Graphics& graphics, RectF rect, float radius, Color fill, Color stroke) {
    GraphicsPath path;
    roundedPath(path, rect, radius);
    SolidBrush brush(fill);
    graphics.FillPath(&brush, &path);
    if (stroke.GetAlpha()) {
        Pen pen(stroke, 1);
        graphics.DrawPath(&pen, &path);
    }
}

void label(Graphics& graphics, const wchar_t* value, RectF rect, float size,
           Color color = ink, bool bold = false, bool center = false) {
    FontFamily family(L"Segoe UI");
    Font font(&family, size, bold ? FontStyleBold : FontStyleRegular, UnitPixel);
    SolidBrush brush(color);
    StringFormat format;
    if (center) {
        format.SetAlignment(StringAlignmentCenter);
        format.SetLineAlignment(StringAlignmentCenter);
    }
    graphics.DrawString(value, -1, &font, rect, &format, &brush);
}

void renderQuality(Graphics& graphics) {
    graphics.SetSmoothingMode(SmoothingModeHighQuality);
    graphics.SetInterpolationMode(InterpolationModeHighQualityBicubic);
    graphics.SetPixelOffsetMode(PixelOffsetModeHalf);
    graphics.SetCompositingQuality(CompositingQualityHighQuality);
    graphics.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);
}

void paintSonar(Graphics& graphics, ULONGLONG elapsed) {
    const auto saved = graphics.Save();
    graphics.SetClip(Rect(0, 58, 270, height - 58), CombineModeIntersect);
    LinearGradientBrush wash(Rect(0, 58, 270, height - 58), Color(51, 47, 32), background, 65.0f);
    graphics.FillRectangle(&wash, 0, 58, 270, height - 58);
    const float phase = static_cast<float>(elapsed % 6200) / 6200.0f;
    const float drift = phase * 20.0f;
    for (float base = 5; base <= 440; base += 20) {
        const float radius = base + drift;
        const float crest = (std::sin((radius / 96.0f - phase) * 6.2831853f) + 1.0f) * 0.5f;
        const float fade = radius < 25 ? (radius - 5) / 20.0f : 1.0f;
        Pen wave(Color(static_cast<BYTE>(fade * (19.0f + crest * 9.0f)), 235, 204, 145), 0.85f);
        graphics.DrawEllipse(&wave, 203.0f - radius, 140.0f - radius, radius * 2, radius * 2);
    }
    box(graphics, {60, 113, 150, 150}, 25, Color(212, 18, 26, 21), Color(125, 235, 204, 145));
    if (logo) graphics.DrawImage(logo, 76, 129, 118, 118);
    label(graphics, L"IdleStrap", {27, 276, 216, 42}, 30, ink, true, true);
    label(graphics, L"Windows 64 bits  ·  v" IDLESTRAP_SETUP_VERSION, {26, 373, 218, 30}, 13, muted, false, true);
    graphics.Restore(saved);
}

void paint(Graphics& graphics, ULONGLONG elapsed) {
    graphics.Clear(background);
    SolidBrush chrome(Color(21, 30, 25));
    graphics.FillRectangle(&chrome, 0, 0, width, 57);
    Pen line(border, 1);
    graphics.DrawLine(&line, 0, 57, width, 57);
    if (logo) graphics.DrawImage(logo, 25, 13, 29, 29);
    label(graphics, L"IdleStrap", {62, 16, 160, 24}, 17, ink, true);

    paintSonar(graphics, elapsed);
    graphics.DrawLine(&line, 270, 58, 270, height);

    const bool intro = stage == Stage::Welcome;
    const bool confirm = stage == Stage::Confirm;
    const bool working = stage == Stage::Installing;
    const bool done = stage == Stage::Success;
    const wchar_t* step = intro ? L"01  /  BOAS-VINDAS" : confirm ? L"02  /  CONFIRMAÇÃO" : L"03  /  INSTALAÇÃO";
    const wchar_t* title = intro ? L"Bem-vindo ao IdleStrap" : confirm ? L"Pronto para instalar?" :
        working ? L"Instalando o IdleStrap" : done ? L"Tudo pronto" : L"A instalação falhou";
    const wchar_t* detail = intro ? L"Gerencie suas contas e sessões do Roblox\nem um só lugar." :
        confirm ? L"A instalação é feita para o seu usuário do Windows. Feche o IdleStrap se ele estiver aberto." :
        working ? L"Aguarde enquanto o Windows prepara o aplicativo e os componentes necessários." :
        done ? L"Você pode abrir o IdleStrap pelo menu Iniciar." : failure.c_str();
    label(graphics, step, {304, 91, 388, 22}, 12, gold, true);
    label(graphics, title, {304, 122, 412, 56}, 30, ink, true);
    label(graphics, detail, {305, 177, 396, 67}, 16, muted);

    if (working || done) {
        box(graphics, {305, 271, 394, 8}, 4, Color(42, 55, 46), Color(0, 0, 0, 0));
        if (done) {
            box(graphics, {305, 271, 394, 8}, 4, green, Color(0, 0, 0, 0));
        } else {
            const float phase = animationsEnabled ? static_cast<float>(elapsed % 1700) / 1700 : 0.5f;
            graphics.SetClip(RectF(305, 270, 394, 10));
            box(graphics, {210 + 489 * phase, 271, 95, 8}, 4, gold, Color(0, 0, 0, 0));
            graphics.ResetClip();
        }
        label(graphics, done ? L"Instalação concluída" : L"Instalação em andamento", {305, 289, 393, 28}, 13, done ? green : muted);
    } else if (intro || confirm) {
        box(graphics, {304, 249, 396, 77}, 11, Color(24, 34, 28), border);
        label(graphics, intro ? L"Instalação limpa" : L"Componente do Windows", {319, 260, 360, 20}, 14, ink, true);
        label(graphics, intro ? L"O pacote não inclui contas ou configurações pessoais." :
            L"O WebView2 será baixado somente se estiver ausente.", {319, 285, 360, 31}, 13, muted);
    }
    graphics.DrawLine(&line, 304, 355, 699, 355);
}

bool resource(int id, const void*& bytes, DWORD& size) {
    const auto info = FindResourceW(module, MAKEINTRESOURCEW(id), RT_RCDATA);
    if (!info) return false;
    size = SizeofResource(module, info);
    bytes = LockResource(LoadResource(module, info));
    return bytes && size;
}

bool startInstaller() {
    failure.clear();
    if (HANDLE running = OpenMutexW(SYNCHRONIZE, FALSE, L"Local\\IdleStrap.Desktop")) {
        CloseHandle(running);
        failure = L"Saia do IdleStrap pelo ícone da bandeja do Windows e tente novamente.";
        return false;
    }
    const void* bytes;
    DWORD size;
    if (!resource(packageId, bytes, size)) return false;
    wchar_t directory[MAX_PATH], unique[40];
    const DWORD length = GetTempPathW(MAX_PATH, directory);
    GUID guid;
    if (!length || length >= MAX_PATH || FAILED(CoCreateGuid(&guid)) || !StringFromGUID2(guid, unique, 40)) return false;
    tempFile = std::wstring(directory) + L"IdleStrap-" + unique + L".exe";
    const auto file = CreateFileW(tempFile.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) { tempFile.clear(); return false; }
    DWORD written = 0;
    const bool saved = WriteFile(file, bytes, size, &written, nullptr) && written == size;
    CloseHandle(file);
    if (saved) {
        std::wstring args = L"\"" + tempFile + L"\" /S";
        STARTUPINFOW startup{sizeof(startup)};
        PROCESS_INFORMATION process{};
        if (CreateProcessW(tempFile.c_str(), args.data(), nullptr, nullptr, FALSE, 0, nullptr, directory, &startup, &process)) {
            CloseHandle(process.hThread);
            installer = process.hProcess;
            return true;
        }
    }
    DeleteFileW(tempFile.c_str());
    tempFile.clear();
    return false;
}

void refresh(HWND window) {
    SetWindowTextW(primary, stage == Stage::Welcome ? L"Continuar" : stage == Stage::Confirm ? L"Instalar" :
        stage == Stage::Success ? L"Concluir" : stage == Stage::Failed ? L"Tentar novamente" : L"Instalando…");
    SetWindowTextW(secondary, stage == Stage::Confirm ? L"Voltar" : L"Cancelar");
    ShowWindow(secondary, stage == Stage::Success || stage == Stage::Installing ? SW_HIDE : SW_SHOW);
    EnableWindow(primary, stage != Stage::Installing);
    EnableWindow(closeButton, stage != Stage::Installing);
    InvalidateRect(window, nullptr, FALSE);
    if (stage != Stage::Installing) SetFocus(primary);
}

void layout() {
    MoveWindow(closeButton, pixels(690), pixels(11), pixels(32), pixels(34), TRUE);
    MoveWindow(secondary, pixels(secondaryX), pixels(actionY), pixels(actionWidth), pixels(actionHeight), TRUE);
    MoveWindow(primary, pixels(primaryX), pixels(actionY), pixels(actionWidth), pixels(actionHeight), TRUE);
}

void updateSonarTimer(HWND window) {
    BOOL enabled = TRUE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &enabled, 0);
    animationsEnabled = enabled != FALSE;
    if (animationsEnabled) SetTimer(window, sonarTimer, 40, nullptr);
    else KillTimer(window, sonarTimer);
    InvalidateRect(window, nullptr, FALSE);
}

void paintButton(Graphics& graphics, float wide, float tall, int id, const wchar_t* name, UINT state) {
    const bool main = id == nextId;
    const bool closing = id == closeId;
    const bool active = (state & ODS_DISABLED) == 0;
    const bool down = (state & ODS_SELECTED) != 0;
    SolidBrush surface(closing ? Color(21, 30, 25) : background);
    graphics.FillRectangle(&surface, 0.0f, 0.0f, wide, tall);
    const RectF bounds{1.5f, 1.5f, wide - 3, tall - 3};
    const Color text = main && active ? Color(31, 29, 22) : active ? ink : muted;
    if (main && active) {
        GraphicsPath shape;
        roundedPath(shape, bounds, 10);
        LinearGradientBrush fill(bounds, down ? Color(224, 195, 137) : Color(249, 224, 176),
            down ? Color(211, 174, 114) : Color(230, 192, 131), LinearGradientModeVertical);
        graphics.FillPath(&fill, &shape);
        Pen outline(state & ODS_FOCUS ? Color(255, 245, 218) : Color(246, 218, 163), 1);
        graphics.DrawPath(&outline, &shape);
    } else {
        box(graphics, bounds, closing ? 8.0f : 10.0f, down ? Color(49, 64, 53) : Color(25, 37, 30),
            state & ODS_FOCUS ? Color(226, 238, 225) : border);
    }
    const bool next = main && active && (stage == Stage::Welcome || stage == Stage::Confirm);
    label(graphics, closing ? L"×" : name, {0, -1, wide - (next ? 19.0f : 0), tall}, closing ? 18 : 14, text, !closing, true);
    if (next) {
        Pen arrow(text, 1.6f);
        arrow.SetStartCap(LineCapRound);
        arrow.SetEndCap(LineCapRound);
        arrow.SetLineJoin(LineJoinRound);
        const PointF points[]{{wide - 22, tall / 2 - 4}, {wide - 18, tall / 2}, {wide - 22, tall / 2 + 4}};
        graphics.DrawLines(&arrow, points, 3);
    }
}

#ifdef IDLESTRAP_ART_PREVIEW
bool savePreview(const wchar_t* file, ULONGLONG elapsed) {
    Bitmap frame(width, height, PixelFormat24bppRGB);
    Graphics graphics(&frame);
    renderQuality(graphics);
    paint(graphics, elapsed);
    graphics.TranslateTransform(690, 11);
    paintButton(graphics, 32, 34, closeId, L"Fechar", 0);
    graphics.ResetTransform();
    graphics.TranslateTransform(secondaryX, actionY);
    paintButton(graphics, actionWidth, actionHeight, backId, L"Cancelar", 0);
    graphics.ResetTransform();
    graphics.TranslateTransform(primaryX, actionY);
    paintButton(graphics, actionWidth, actionHeight, nextId, L"Continuar", 0);
    const CLSID png = {0x557cf406, 0x1a04, 0x11d3, {0x9a, 0x73, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e}};
    return frame.Save(file, &png, nullptr) == Ok;
}
#endif

LRESULT CALLBACK windowProc(HWND window, UINT message, WPARAM w, LPARAM l) {
    switch (message) {
    case WM_CREATE: {
        auto button = [window](int id, const wchar_t* name) {
            return CreateWindowW(L"BUTTON", name, WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
                0, 0, 0, 0, window, reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)), module, nullptr);
        };
        primary = button(nextId, L"Continuar");
        secondary = button(backId, L"Cancelar");
        closeButton = button(closeId, L"Fechar");
        if (!primary || !secondary || !closeButton) return -1;
        dpi = GetDpiForWindow(window);
        layout();
        updateSonarTimer(window);
        return 0;
    }
    case WM_SETTINGCHANGE:
        updateSonarTimer(window);
        return 0;
    case WM_DPICHANGED: {
        dpi = HIWORD(w);
        auto* bounds = reinterpret_cast<RECT*>(l);
        SetWindowPos(window, nullptr, bounds->left, bounds->top, pixels(width), pixels(height), SWP_NOZORDER | SWP_NOACTIVATE);
        layout();
        return 0;
    }
    case WM_NCHITTEST: {
        POINT point{GET_X_LPARAM(l), GET_Y_LPARAM(l)};
        ScreenToClient(window, &point);
        if (point.y >= 0 && point.y < pixels(57) && point.x < pixels(680)) return HTCAPTION;
        return HTCLIENT;
    }
    case WM_DRAWITEM: {
        const auto& item = *reinterpret_cast<DRAWITEMSTRUCT*>(l);
        Graphics graphics(item.hDC);
        graphics.ScaleTransform(dpi / 96.0f, dpi / 96.0f);
        renderQuality(graphics);
        const float wide = (item.rcItem.right - item.rcItem.left) * 96.0f / dpi;
        const float tall = (item.rcItem.bottom - item.rcItem.top) * 96.0f / dpi;
        wchar_t name[64];
        GetWindowTextW(item.hwndItem, name, 64);
        paintButton(graphics, wide, tall, item.CtlID, name, item.itemState);
        return TRUE;
    }
    case WM_PAINT: {
        PAINTSTRUCT ps;
        const auto dc = BeginPaint(window, &ps);
        const auto buffer = CreateCompatibleDC(dc);
        const auto frame = CreateCompatibleBitmap(dc, pixels(width), pixels(height));
        const auto previous = SelectObject(buffer, frame);
        {
            Graphics graphics(buffer);
            graphics.ScaleTransform(dpi / 96.0f, dpi / 96.0f);
            renderQuality(graphics);
            const ULONGLONG elapsed = animationsEnabled ? GetTickCount64() : 0;
            if (ps.rcPaint.top >= pixels(58) && ps.rcPaint.right <= pixels(270)) paintSonar(graphics, elapsed);
            else paint(graphics, elapsed);
        }
        const auto& dirty = ps.rcPaint;
        BitBlt(dc, dirty.left, dirty.top, dirty.right - dirty.left, dirty.bottom - dirty.top,
            buffer, dirty.left, dirty.top, SRCCOPY);
        SelectObject(buffer, previous);
        DeleteObject(frame);
        DeleteDC(buffer);
        EndPaint(window, &ps);
        return 0;
    }
    case WM_COMMAND:
        switch (LOWORD(w)) {
        case closeId: return SendMessageW(window, WM_CLOSE, 0, 0);
        case backId:
            if (stage != Stage::Confirm) return SendMessageW(window, WM_CLOSE, 0, 0);
            stage = Stage::Welcome;
            break;
        case nextId:
            if (stage == Stage::Success) return SendMessageW(window, WM_CLOSE, 0, 0);
            if (stage == Stage::Welcome) stage = Stage::Confirm;
            else if (stage == Stage::Confirm || stage == Stage::Failed) {
                if (startInstaller()) {
                    stage = Stage::Installing;
                    SetTimer(window, installTimer, 35, nullptr);
                } else {
                    stage = Stage::Failed;
                    if (failure.empty()) failure = L"Não foi possível iniciar o instalador interno.";
                }
            }
            break;
        default: return 0;
        }
        refresh(window);
        return 0;
    case WM_TIMER:
        if (w == sonarTimer) {
            if (stage != Stage::Installing && IsWindowVisible(window) && !IsIconic(window)) {
                const RECT sonar{0, pixels(58), pixels(270), pixels(height)};
                InvalidateRect(window, &sonar, FALSE);
            }
            return 0;
        }
        if (w != installTimer) return 0;
        if (installer && WaitForSingleObject(installer, 0) != WAIT_TIMEOUT) {
            DWORD code;
            const bool exited = GetExitCodeProcess(installer, &code) != FALSE;
            CloseHandle(installer);
            installer = nullptr;
            DeleteFileW(tempFile.c_str());
            tempFile.clear();
            KillTimer(window, installTimer);
            stage = exited && code == 0 ? Stage::Success : Stage::Failed;
            if (stage == Stage::Failed) {
                failure = exited ? L"O instalador foi interrompido. Código " + std::to_wstring(code) + L"." :
                    L"Não foi possível confirmar o fim da instalação.";
            }
            refresh(window);
        } else InvalidateRect(window, nullptr, FALSE);
        return 0;
    case WM_CLOSE:
        if (stage != Stage::Installing) DestroyWindow(window);
        return 0;
    case WM_DESTROY: PostQuitMessage(stage == Stage::Failed ? 1 : 0); return 0;
    }
    return DefWindowProcW(window, message, w, l);
}
} // namespace

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR, int) {
    module = instance;
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    GdiplusStartupInput gdiplus;
    ULONG_PTR token;
    if (GdiplusStartup(&token, &gdiplus, nullptr) != Ok) return 1;
    const void* bytes;
    DWORD length;
    if (resource(logoId, bytes, length) && SUCCEEDED(CreateStreamOnHGlobal(nullptr, TRUE, &logoStream)) &&
        SUCCEEDED(logoStream->Write(bytes, length, nullptr))) {
        LARGE_INTEGER start{};
        logoStream->Seek(start, STREAM_SEEK_SET, nullptr);
        logo = Bitmap::FromStream(logoStream);
    }
#ifdef IDLESTRAP_ART_PREVIEW
    const int saved = savePreview(L"IdleStrap-Setup-Previa.png", 2100) &&
        savePreview(L"IdleStrap-Setup-Sonar.png", 4200) ? 0 : 1;
    delete logo;
    if (logoStream) logoStream->Release();
    GdiplusShutdown(token);
    return saved;
#endif
    WNDCLASSW cls{};
    cls.lpfnWndProc = windowProc;
    cls.hInstance = instance;
    cls.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    cls.hIcon = LoadIconW(instance, MAKEINTRESOURCEW(1));
    cls.lpszClassName = L"IdleStrap.Setup.Window";
    RegisterClassW(&cls);
    RECT desktop;
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &desktop, 0);
    dpi = GetDpiForSystem();
    HWND window = CreateWindowExW(WS_EX_APPWINDOW | WS_EX_CONTROLPARENT, cls.lpszClassName,
        L"Instalação do IdleStrap", WS_POPUP | WS_CLIPCHILDREN,
        desktop.left + (desktop.right - desktop.left - pixels(width)) / 2,
        desktop.top + (desktop.bottom - desktop.top - pixels(height)) / 2,
        pixels(width), pixels(height), nullptr, nullptr, instance, nullptr);
    int result = 1;
    if (window) {
        ShowWindow(window, SW_SHOW);
        SetFocus(primary);
        MSG msg{};
        while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
            if (msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE) SendMessageW(window, WM_CLOSE, 0, 0);
            else if (msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN && GetFocus() == primary && IsWindowEnabled(primary))
                SendMessageW(primary, BM_CLICK, 0, 0);
            else if (!IsDialogMessageW(window, &msg)) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        result = static_cast<int>(msg.wParam);
    }
    delete logo;
    if (logoStream) logoStream->Release();
    GdiplusShutdown(token);
    return result;
}
