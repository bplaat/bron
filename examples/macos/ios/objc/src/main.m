#import <UIKit/UIKit.h>

// MARK: ViewController
@interface ViewController : UIViewController
@property(strong, nonatomic) UILabel* label;
@end

@implementation ViewController

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = [UIColor colorWithRed:0x05 / 255.0 green:0x44 / 255.0 blue:0x5e / 255.0 alpha:1];
    _label = [UILabel new];
    _label.text = @"Hello iOS!";
    _label.font = [UIFont systemFontOfSize:48];
    _label.textAlignment = NSTextAlignmentCenter;
    [self.view addSubview:_label];
}

- (void)viewWillLayoutSubviews {
    [super viewWillLayoutSubviews];
    _label.frame = self.view.bounds;
}

@end

// MARK: AppDelegate
@interface AppDelegate : UIResponder <UIApplicationDelegate>
@end

@implementation AppDelegate
@end

// MARK: SceneDelegate
@interface SceneDelegate : UIResponder <UIWindowSceneDelegate>
@property(strong, nonatomic) UIWindow* window;
@end

@implementation SceneDelegate

- (void)scene:(UIScene*)scene willConnectToSession:(UISceneSession*)session options:(UISceneConnectionOptions*)options {
    (void)session;
    (void)options;
    _window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene*)scene];
    _window.overrideUserInterfaceStyle = UIUserInterfaceStyleDark;
    _window.rootViewController = [ViewController new];
    [_window makeKeyAndVisible];

    NSLog(@"Hello iOS!");
}

@end

// MARK: Main
int main(int argc, char** argv) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass([AppDelegate class]));
    }
}
