/*
 * Copyright (c) 2022-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use std::cell::RefCell;
use std::env;
use std::ffi::{CString, c_char};
use std::ptr::null_mut;

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject as Object};
use objc2::{class, define_class, msg_send};
use objc2_core_foundation::{CGRect, cfstr};

use crate::headers::{
    NSLog, NSTEXT_ALIGNMENT_CENTER, UI_USER_INTERFACE_STYLE_DARK, UIApplicationMain,
};

mod headers;

// MARK: ViewController
#[derive(Default)]
struct ViewControllerIvars {
    label: RefCell<Option<Retained<Object>>>,
}

define_class!(
    #[unsafe(super(UIViewController))]
    #[name = "ViewController"]
    #[ivars = ViewControllerIvars]
    struct ViewController;

    impl ViewController {
        #[unsafe(method_id(init))]
        fn _init(this: Allocated<Self>) -> Option<Retained<Self>> {
            unsafe { msg_send![super(this.set_ivars(ViewControllerIvars::default())), init] }
        }

        #[unsafe(method(viewDidLoad))]
        fn _view_did_load(&self) { self.view_did_load(); }

        #[unsafe(method(viewWillLayoutSubviews))]
        fn _view_will_layout_subviews(&self) { self.view_will_layout_subviews(); }
    }
);

impl ViewController {
    fn view_did_load(&self) {
        unsafe {
            let _: () = msg_send![super(self), viewDidLoad];
            let view: Retained<Object> = msg_send![self, view];

            let background_color: Retained<Object> = msg_send![class!(UIColor), colorWithRed:(0x05 as f64) / 255.0, green:(0x44 as f64) / 255.0, blue:(0x5e as f64) / 255.0, alpha:1.0];
            let _: () = msg_send![&view, setBackgroundColor:&*background_color];

            let label: Retained<Object> = msg_send![class!(UILabel), new];
            let _: () = msg_send![&label, setText:cfstr!("Hello iOS!")];
            let font: Retained<Object> = msg_send![class!(UIFont), systemFontOfSize:48.0];
            let _: () = msg_send![&label, setFont:&*font];
            let _: () = msg_send![&label, setTextAlignment:NSTEXT_ALIGNMENT_CENTER];
            let _: () = msg_send![&view, addSubview:&*label];
            self.ivars().label.replace(Some(label));
        }
    }

    fn view_will_layout_subviews(&self) {
        unsafe {
            let _: () = msg_send![super(self), viewWillLayoutSubviews];
            let view: Retained<Object> = msg_send![self, view];
            let bounds: CGRect = msg_send![&view, bounds];
            let label = self.ivars().label.borrow().clone();
            if let Some(label) = label {
                let _: () = msg_send![&label, setFrame:bounds];
            }
        }
    }
}

// MARK: AppDelegate
define_class!(
    #[unsafe(super(UIResponder))]
    #[name = "AppDelegate"]
    struct AppDelegate;
);

// MARK: SceneDelegate
#[derive(Default)]
struct SceneDelegateIvars {
    window: RefCell<Option<Retained<Object>>>,
}

define_class!(
    #[unsafe(super(UIResponder))]
    #[name = "SceneDelegate"]
    #[ivars = SceneDelegateIvars]
    struct SceneDelegate;

    impl SceneDelegate {
        #[unsafe(method_id(init))]
        fn _init(this: Allocated<Self>) -> Option<Retained<Self>> {
            unsafe { msg_send![super(this.set_ivars(SceneDelegateIvars::default())), init] }
        }

        #[unsafe(method(scene:willConnectToSession:options:))]
        fn _scene_will_connect(&self, scene: &Object, _session: &Object, _options: &Object) {
            self.scene_will_connect(scene);
        }
    }
);

impl SceneDelegate {
    fn scene_will_connect(&self, scene: &Object) {
        unsafe {
            let window: Allocated<Object> = msg_send![class!(UIWindow), alloc];
            let window: Retained<Object> = msg_send![window, initWithWindowScene:scene];
            let _: () =
                msg_send![&window, setOverrideUserInterfaceStyle:UI_USER_INTERFACE_STYLE_DARK];
            let view_controller: Retained<ViewController> = msg_send![class!(ViewController), new];
            let _: () = msg_send![&window, setRootViewController:&*view_controller];
            let _: () = msg_send![&window, makeKeyAndVisible];
            self.ivars().window.replace(Some(window));
            NSLog(cfstr!("Hello iOS!"));
        }
    }
}

// MARK: Main
fn main() {
    // Register classes
    let _ = ViewController::class();
    let _ = AppDelegate::class();
    unsafe {
        let protocol = objc2::ffi::objc_getProtocol(c"UIWindowSceneDelegate".as_ptr());
        objc2::ffi::class_addProtocol(SceneDelegate::class().cast::<AnyClass>(), protocol);
    }

    // Start application
    let app_delegate_name = cfstr!("AppDelegate");
    autoreleasepool(|_| {
        let mut args: Vec<Vec<u8>> = env::args()
            .map(|arg| CString::new(arg).expect("application arguments cannot contain NUL bytes"))
            .map(CString::into_bytes_with_nul)
            .collect();
        let argc = i32::try_from(args.len()).expect("too many application arguments");
        let mut argv: Vec<*mut c_char> = args
            .iter_mut()
            .map(|arg| arg.as_mut_ptr().cast::<c_char>())
            .collect();
        argv.push(null_mut());
        let _ =
            unsafe { UIApplicationMain(argc, argv.as_mut_ptr(), null_mut(), app_delegate_name) };
    });
}
