#import <Cocoa/Cocoa.h>
#import <OpenGL/gl3.h>
#import <QuartzCore/QuartzCore.h>

typedef struct {
    GLfloat position[2];
    GLfloat color[4];
} Vertex;

static const Vertex vertices[] = {
    {.position = {0.0f, 0.75f}, .color = {1.0f, 0.1f, 0.1f, 1.0f}},
    {.position = {-0.7f, -0.6f}, .color = {0.1f, 1.0f, 0.2f, 1.0f}},
    {.position = {0.7f, -0.6f}, .color = {0.1f, 0.3f, 1.0f, 1.0f}},
};

static const GLchar vertexShaderSource[] = {
#embed "shader.vert"
    , 0};

static const GLchar fragmentShaderSource[] = {
#embed "shader.frag"
    , 0};

static GLuint compileShader(GLenum type, const GLchar* source) {
    GLuint shader = glCreateShader(type);
    glShaderSource(shader, 1, &source, NULL);
    glCompileShader(shader);

    GLint compiled = GL_FALSE;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &compiled);
    if (compiled == GL_TRUE) {
        return shader;
    }

    GLint logLength = 0;
    glGetShaderiv(shader, GL_INFO_LOG_LENGTH, &logLength);
    NSMutableData* logData = [NSMutableData dataWithLength:(NSUInteger)MAX(logLength, 1)];
    glGetShaderInfoLog(shader, logLength, NULL, logData.mutableBytes);
    NSLog(@"Could not compile OpenGL shader: %s", (const char*)logData.bytes);
    glDeleteShader(shader);
    return 0;
}

static GLuint createProgram(void) {
    GLuint vertexShader = compileShader(GL_VERTEX_SHADER, vertexShaderSource);
    if (vertexShader == 0) {
        return 0;
    }

    GLuint fragmentShader = compileShader(GL_FRAGMENT_SHADER, fragmentShaderSource);
    if (fragmentShader == 0) {
        glDeleteShader(vertexShader);
        return 0;
    }

    GLuint program = glCreateProgram();
    glAttachShader(program, vertexShader);
    glAttachShader(program, fragmentShader);
    glLinkProgram(program);
    glDeleteShader(vertexShader);
    glDeleteShader(fragmentShader);

    GLint linked = GL_FALSE;
    glGetProgramiv(program, GL_LINK_STATUS, &linked);
    if (linked == GL_TRUE) {
        return program;
    }

    GLint logLength = 0;
    glGetProgramiv(program, GL_INFO_LOG_LENGTH, &logLength);
    NSMutableData* logData = [NSMutableData dataWithLength:(NSUInteger)MAX(logLength, 1)];
    glGetProgramInfoLog(program, logLength, NULL, logData.mutableBytes);
    NSLog(@"Could not link OpenGL program: %s", (const char*)logData.bytes);
    glDeleteProgram(program);
    return 0;
}

@interface RenderLayer : CAOpenGLLayer
@end

@implementation RenderLayer {
    GLuint _program;
    GLuint _vertexArray;
    GLuint _vertexBuffer;
}

- (CGLPixelFormatObj)copyCGLPixelFormatForDisplayMask:(uint32_t)mask {
    CGLPixelFormatAttribute attributes[] = {
        kCGLPFAOpenGLProfile, (CGLPixelFormatAttribute)NSOpenGLProfileVersion4_1Core,
        kCGLPFADisplayMask,   (CGLPixelFormatAttribute)mask,
        kCGLPFAColorSize,     24,
        kCGLPFAAlphaSize,     8,
        kCGLPFAAccelerated,   0,
    };
    CGLPixelFormatObj format = NULL;
    GLint count = 0;
    CGLChoosePixelFormat(attributes, &format, &count);
    return format;
}

- (void)prepareOpenGL {
    NSLog(@"OpenGL version: %s, device: %s", glGetString(GL_VERSION), glGetString(GL_RENDERER));

    _program = createProgram();
    if (_program == 0) {
        [NSApp terminate:nil];
        return;
    }

    glGenVertexArrays(1, &_vertexArray);
    glBindVertexArray(_vertexArray);

    glGenBuffers(1, &_vertexBuffer);
    glBindBuffer(GL_ARRAY_BUFFER, _vertexBuffer);
    glBufferData(GL_ARRAY_BUFFER, sizeof(vertices), vertices, GL_STATIC_DRAW);

    glEnableVertexAttribArray(0);
    glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, sizeof(Vertex), (const void*)offsetof(Vertex, position));
    glEnableVertexAttribArray(1);
    glVertexAttribPointer(1, 4, GL_FLOAT, GL_FALSE, sizeof(Vertex), (const void*)offsetof(Vertex, color));

    glBindBuffer(GL_ARRAY_BUFFER, 0);
    glBindVertexArray(0);
    glClearColor(0.015f, 0.02f, 0.04f, 1.0f);
}

- (void)drawInCGLContext:(CGLContextObj)context
             pixelFormat:(CGLPixelFormatObj)format
            forLayerTime:(CFTimeInterval)time
             displayTime:(const CVTimeStamp*)timestamp {
    CGLSetCurrentContext(context);
    if (_program == 0) {
        [self prepareOpenGL];
    }
    glClear(GL_COLOR_BUFFER_BIT);
    glUseProgram(_program);
    glBindVertexArray(_vertexArray);
    glDrawArrays(GL_TRIANGLES, 0, 3);
    glBindVertexArray(0);
    glUseProgram(0);

    [super drawInCGLContext:context pixelFormat:format forLayerTime:time displayTime:timestamp];
}

- (void)releaseCGLContext:(CGLContextObj)context {
    _program = 0;
    [super releaseCGLContext:context];
}

@end

@interface AppDelegate : NSObject <NSApplicationDelegate, NSWindowDelegate>
@property(nonatomic, strong) NSWindow* window;
@property(nonatomic, strong) CALayer* renderLayer;
@end

@implementation AppDelegate

- (void)applicationDidFinishLaunching:(NSNotification*)notification {
    (void)notification;

    NSMenu* mainMenu = [NSMenu new];
    NSApp.mainMenu = mainMenu;

    NSMenuItem* appMenuItem = [NSMenuItem new];
    [mainMenu addItem:appMenuItem];

    NSMenu* appMenu = [NSMenu new];
    appMenuItem.submenu = appMenu;
    [appMenu addItem:[[NSMenuItem alloc] initWithTitle:@"Quit Triangle"
                                                action:@selector(terminate:)
                                         keyEquivalent:@"q"]];

    NSRect frame = NSMakeRect(0, 0, 1024, 768);
    self.window = [[NSWindow alloc] initWithContentRect:frame
                                              styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                        NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
    self.window.releasedWhenClosed = NO;
    self.window.title = @"OpenGL Triangle";
    self.window.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    CGFloat windowX = (NSWidth(self.window.screen.frame) - NSWidth(self.window.frame)) / 2;
    CGFloat windowY = (NSHeight(self.window.screen.frame) - NSHeight(self.window.frame)) / 2;
    [self.window setFrame:NSMakeRect(windowX, windowY, NSWidth(self.window.frame), NSHeight(self.window.frame))
                  display:YES];
    self.window.minSize = NSMakeSize(480, 360);

    NSView* content = self.window.contentView;
    content.wantsLayer = YES;
    RenderLayer* layer = [RenderLayer layer];
    layer.frame = content.bounds;
    layer.contentsScale = self.window.backingScaleFactor;
    layer.opaque = YES;
    layer.colorspace = NSColorSpace.sRGBColorSpace.CGColorSpace;
    layer.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
    layer.needsDisplayOnBoundsChange = YES;
    [content.layer addSublayer:layer];
    self.renderLayer = layer;
    self.window.delegate = self;
    [layer setNeedsDisplay];

    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    [NSApp activateIgnoringOtherApps:YES];
    [self.window makeKeyAndOrderFront:nil];
}

- (void)windowDidChangeBackingProperties:(NSNotification*)notification {
    (void)notification;
    self.renderLayer.contentsScale = self.window.backingScaleFactor;
    [self.renderLayer setNeedsDisplay];
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)sender {
    (void)sender;
    return YES;
}

@end

int main(void) {
    @autoreleasepool {
        NSApplication* app = NSApplication.sharedApplication;
        AppDelegate* delegate = [AppDelegate new];
        app.delegate = delegate;
        [app run];
    }
    return EXIT_SUCCESS;
}
