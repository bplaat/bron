// Draws a rotating colored triangle with Direct3D 9.

#include <d3d9.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
// After windows.h, which it needs
#include <commctrl.h>

typedef struct {
    float position[3];
    D3DCOLOR color;
} Vertex;

#define VERTEX_FVF (D3DFVF_XYZ | D3DFVF_DIFFUSE)

static const Vertex vertices[3] = {
    {{0.0f, 1.0f, 0.0f}, 0xffff1a1a},
    {{-1.0f, -1.0f, 0.0f}, 0xff1aff33},
    {{1.0f, -1.0f, 0.0f}, 0xff1a4dff},
};

typedef struct {
    IDirect3D9* d3d;
    IDirect3DDevice9* device;
    IDirect3DVertexBuffer9* vertices;
    D3DPRESENT_PARAMETERS present;
    BOOL resized;
} Triangle;

// A right handed perspective projection to the depth range of Direct3D, like the other examples use
static void perspective(D3DMATRIX* m, float fov, float aspect, float near_z, float far_z) {
    float y = 1.0f / tanf(fov / 2.0f);
    memset(m, 0, sizeof(*m));
    m->_11 = y / aspect;
    m->_22 = y;
    m->_33 = far_z / (near_z - far_z);
    m->_34 = -1.0f;
    m->_43 = near_z * far_z / (near_z - far_z);
}

static BOOL triangle_create_resources(Triangle* triangle) {
    IDirect3DDevice9* device = triangle->device;
    void* data;
    if (FAILED(IDirect3DDevice9_CreateVertexBuffer(device, sizeof(vertices), D3DUSAGE_WRITEONLY, VERTEX_FVF,
                                                   D3DPOOL_MANAGED, &triangle->vertices, NULL)) ||
        FAILED(IDirect3DVertexBuffer9_Lock(triangle->vertices, 0, 0, &data, 0)))
        return FALSE;
    memcpy(data, vertices, sizeof(vertices));
    IDirect3DVertexBuffer9_Unlock(triangle->vertices);
    return TRUE;
}

static BOOL triangle_init(Triangle* triangle, HWND window) {
    D3DDISPLAYMODE mode;
    triangle->d3d = Direct3DCreate9(D3D_SDK_VERSION);
    if (!triangle->d3d || FAILED(IDirect3D9_GetAdapterDisplayMode(triangle->d3d, D3DADAPTER_DEFAULT, &mode)))
        return FALSE;

    memset(&triangle->present, 0, sizeof(triangle->present));
    triangle->present.Windowed = TRUE;
    triangle->present.SwapEffect = D3DSWAPEFFECT_DISCARD;
    // Presents without waiting for the vertical blank like Direct3D 8 in a window, the title shows the frame rate
    triangle->present.PresentationInterval = D3DPRESENT_INTERVAL_IMMEDIATE;
    triangle->present.BackBufferFormat = mode.Format;
    return SUCCEEDED(IDirect3D9_CreateDevice(triangle->d3d, D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, window,
                                             D3DCREATE_HARDWARE_VERTEXPROCESSING | D3DCREATE_FPU_PRESERVE,
                                             &triangle->present, &triangle->device)) &&
           triangle_create_resources(triangle);
}

static void triangle_render(Triangle* triangle, HWND window, float seconds) {
    IDirect3DDevice9* device = triangle->device;
    RECT client;
    D3DMATRIX projection, world;
    HRESULT result = IDirect3DDevice9_TestCooperativeLevel(device);
    // Nothing to draw while minimized or while another program has the device
    if (result == D3DERR_DEVICELOST || IsIconic(window)) {
        Sleep(50);
        return;
    }
    // A new window size or a lost device needs a reset, managed resources survive it
    if (result == D3DERR_DEVICENOTRESET || triangle->resized) {
        triangle->present.BackBufferWidth = 0;
        triangle->present.BackBufferHeight = 0;
        if (FAILED(IDirect3DDevice9_Reset(device, &triangle->present)))
            return;
        triangle->resized = FALSE;
    }

    GetClientRect(window, &client);
    float aspect = client.bottom > 0 ? (float)client.right / (float)client.bottom : 1.0f;
    perspective(&projection, 45.0f * (float)M_PI / 180.0f, aspect, 0.1f, 100.0f);
    // Around the y axis, three units in front of the camera
    memset(&world, 0, sizeof(world));
    world._11 = cosf(seconds);
    world._13 = -sinf(seconds);
    world._22 = 1.0f;
    world._31 = sinf(seconds);
    world._33 = cosf(seconds);
    world._43 = -3.0f;
    world._44 = 1.0f;

    IDirect3DDevice9_Clear(device, 0, NULL, D3DCLEAR_TARGET, D3DCOLOR_XRGB(0, 0, 0), 1.0f, 0);
    if (SUCCEEDED(IDirect3DDevice9_BeginScene(device))) {
        IDirect3DDevice9_SetTransform(device, D3DTS_PROJECTION, &projection);
        IDirect3DDevice9_SetTransform(device, D3DTS_WORLD, &world);
        IDirect3DDevice9_SetRenderState(device, D3DRS_LIGHTING, FALSE);
        IDirect3DDevice9_SetRenderState(device, D3DRS_CULLMODE, D3DCULL_NONE);
        IDirect3DDevice9_SetFVF(device, VERTEX_FVF);
        IDirect3DDevice9_SetStreamSource(device, 0, triangle->vertices, 0, sizeof(Vertex));
        IDirect3DDevice9_DrawPrimitive(device, D3DPT_TRIANGLELIST, 0, 1);
        IDirect3DDevice9_EndScene(device);
    }
    IDirect3DDevice9_Present(device, NULL, NULL, NULL, NULL);
}

static void triangle_destroy(Triangle* triangle) {
    if (triangle->vertices)
        IDirect3DVertexBuffer9_Release(triangle->vertices);
    if (triangle->device)
        IDirect3DDevice9_Release(triangle->device);
    if (triangle->d3d)
        IDirect3D9_Release(triangle->d3d);
}

static Triangle triangle;

static LRESULT CALLBACK window_proc(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
    switch (message) {
        case WM_SIZE:
            triangle.resized = TRUE;
            return 0;
        case WM_KEYDOWN:
            if (wparam == VK_ESCAPE)
                DestroyWindow(window);
            return 0;
        case WM_DESTROY:
            PostQuitMessage(0);
            return 0;
        default:
            return DefWindowProcW(window, message, wparam, lparam);
    }
}

int WINAPI WinMain(HINSTANCE instance, HINSTANCE previous, LPSTR command_line, int show) {
    InitCommonControlsEx(&(INITCOMMONCONTROLSEX){sizeof(INITCOMMONCONTROLSEX), ICC_STANDARD_CLASSES});
    WNDCLASSW window_class = {0};
    window_class.lpfnWndProc = window_proc;
    window_class.hInstance = instance;
    window_class.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    window_class.hbrBackground = (HBRUSH)GetStockObject(BLACK_BRUSH);
    window_class.lpszClassName = L"Triangle";
    RegisterClassW(&window_class);

    RECT rect = {0, 0, 960, 720};
    AdjustWindowRect(&rect, WS_OVERLAPPEDWINDOW, FALSE);
    HWND window =
        CreateWindowExW(0, L"Triangle", L"Direct3D 9 Triangle", WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT,
                        rect.right - rect.left, rect.bottom - rect.top, NULL, NULL, instance, NULL);
    if (!triangle_init(&triangle, window)) {
        MessageBoxW(NULL, L"This program needs a Direct3D 9 graphics adapter with hardware acceleration.",
                    L"Direct3D 9 Triangle", MB_ICONERROR);
        triangle_destroy(&triangle);
        return 1;
    }
    ShowWindow(window, show);
    UpdateWindow(window);

    // The frame rate goes in the title, once a second
    LARGE_INTEGER frequency, started, now;
    QueryPerformanceFrequency(&frequency);
    QueryPerformanceCounter(&started);
    LONGLONG sample_start = started.QuadPart;
    int frames = 0;
    MSG message;
    for (;;) {
        if (PeekMessageW(&message, NULL, 0, 0, PM_REMOVE)) {
            if (message.message == WM_QUIT)
                break;
            TranslateMessage(&message);
            DispatchMessageW(&message);
            continue;
        }
        QueryPerformanceCounter(&now);
        triangle_render(&triangle, window, (float)(now.QuadPart - started.QuadPart) / (float)frequency.QuadPart);
        frames++;
        if (now.QuadPart - sample_start >= frequency.QuadPart) {
            WCHAR title[64];
            swprintf(title, L"Direct3D 9 Triangle - %d FPS",
                     (int)(frames * frequency.QuadPart / (now.QuadPart - sample_start)));
            SetWindowTextW(window, title);
            sample_start = now.QuadPart;
            frames = 0;
        }
    }

    triangle_destroy(&triangle);
    return (int)message.wParam;
}
