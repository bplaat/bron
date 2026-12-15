#import <Cocoa/Cocoa.h>

// MARK: AppDelegate
@interface AppDelegate : NSObject <NSApplicationDelegate>
@property(nonatomic, strong) NSWindow* window;
@end

@implementation AppDelegate

- (void)applicationDidFinishLaunching:(NSNotification*)notification {
    // Create menu
    NSMenu* menubar = [NSMenu new];
    NSApp.mainMenu = menubar;

    NSMenuItem* menuBarItem = [NSMenuItem new];
    [menubar addItem:menuBarItem];

    NSMenu* appMenu = [NSMenu new];
    menuBarItem.submenu = appMenu;

    NSMenuItem* aboutMenuItem = [[NSMenuItem alloc] initWithTitle:@"About BassieTest"
                                                           action:@selector(openAbout:)
                                                    keyEquivalent:@""];
    [appMenu addItem:aboutMenuItem];

    [appMenu addItem:[NSMenuItem separatorItem]];

    NSMenuItem* quitMenuItem = [[NSMenuItem alloc] initWithTitle:@"Quit BassieTest"
                                                          action:@selector(terminate:)
                                                   keyEquivalent:@"q"];
    [appMenu addItem:quitMenuItem];

    // Create window
    NSWindow* window =
        [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 1024, 768)
                                    styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                              NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                                      backing:NSBackingStoreBuffered
                                        defer:NO];
    window.releasedWhenClosed = NO;
    window.title = @"BassieTest";
    window.titlebarAppearsTransparent = YES;
    window.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    CGFloat windowX = (NSWidth(window.screen.frame) - NSWidth(window.frame)) / 2;
    CGFloat windowY = (NSHeight(window.screen.frame) - NSHeight(window.frame)) / 2;
    [window setFrame:NSMakeRect(windowX, windowY, NSWidth(window.frame), NSHeight(window.frame)) display:YES];
    window.minSize = NSMakeSize(320, 240);
    window.backgroundColor = [NSColor colorWithRed:(0x05 / 255.0) green:(0x44 / 255.0) blue:(0x5e / 255.0) alpha:1];
    window.frameAutosaveName = @"window";

    // Show a label centered in the content view
    NSView* content = window.contentView;
    NSTextField* label = [NSTextField labelWithString:@"Hello macOS!"];
    label.font = [NSFont systemFontOfSize:48];
    label.textColor = NSColor.whiteColor;
    [label sizeToFit];
    label.frameOrigin = NSMakePoint(round(NSMidX(content.bounds) - NSWidth(label.frame) / 2),
                                    round(NSMidY(content.bounds) - NSHeight(label.frame) / 2));
    label.autoresizingMask = NSViewMinXMargin | NSViewMaxXMargin | NSViewMinYMargin | NSViewMaxYMargin;
    [content addSubview:label];
    self.window = window;

    // Show window
    NSApp.activationPolicy = NSApplicationActivationPolicyRegular;
    [NSApp activateIgnoringOtherApps:YES];
    [window makeKeyAndOrderFront:nil];
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)sender {
    return YES;
}

- (void)openAbout:(id)sender {
    [NSApp orderFrontStandardAboutPanel:nil];
}

@end

int main(void) {
    @autoreleasepool {
        NSApplication* app = [NSApplication sharedApplication];
        AppDelegate* delegate = [AppDelegate new];
        app.delegate = delegate;
        [app run];
    }
    return EXIT_SUCCESS;
}
