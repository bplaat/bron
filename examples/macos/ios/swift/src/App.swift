import UIKit

// MARK: ViewController
class ViewController: UIViewController {
    let label = UILabel()

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0x05 / 255.0, green: 0x44 / 255.0, blue: 0x5e / 255.0, alpha: 1)
        label.text = "Hello iOS!"
        label.font = UIFont.systemFont(ofSize: 48)
        label.textAlignment = .center
        view.addSubview(label)
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        label.frame = view.bounds
    }
}

// MARK: AppDelegate
@main
class AppDelegate: UIResponder, UIApplicationDelegate {}

// MARK: SceneDelegate
@objc(SceneDelegate)
class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        guard let windowScene = scene as? UIWindowScene else {
            return
        }
        let win = UIWindow(windowScene: windowScene)
        win.overrideUserInterfaceStyle = .dark
        win.rootViewController = ViewController()
        win.makeKeyAndVisible()
        window = win

        NSLog("Hello iOS!")
    }
}
