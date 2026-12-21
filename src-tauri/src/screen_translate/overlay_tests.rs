//! USER32 hit testing on a disposable desktop that is never made active.
//! No cursor movement, input synthesis or access to any real game window.
#![allow(unsafe_code)]
use super::{HitRegion, windows_hit::shape, windows_overlay::apply_ex_styles};
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        System::StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, DESKTOP_CREATEWINDOW, HDESK,
            SetThreadDesktop,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_CHILD, WS_EX_NOACTIVATE, WS_POPUP, WS_VISIBLE,
            WindowFromPoint,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

fn fixture(parent: Option<HWND>) -> HWND {
    unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("BUTTON"),
            w!(""),
            WS_VISIBLE | if parent.is_some() { WS_CHILD } else { WS_POPUP },
            0,
            0,
            320,
            240,
            parent,
            None,
            None,
            None,
        )
        .unwrap()
    }
}

#[test]
fn native_hit_test_passes_gaps_and_passive_art_to_another_thread() {
    // Only the two fixture threads ever attach to this desktop. Their exit
    // destroys any remaining test HWNDs before the desktop handle is closed.
    let name = HSTRING::from(format!("vn-asyik-{}", uuid::Uuid::new_v4()));
    let desktop = unsafe {
        CreateDesktopW(
            &name,
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS::default(),
            DESKTOP_CREATEWINDOW.0,
            None,
        )
        .unwrap()
    };
    let handle = desktop.0 as usize;
    let (send, recv) = std::sync::mpsc::channel();
    let (stop, wait) = std::sync::mpsc::channel::<()>();
    let game = std::thread::spawn(move || unsafe {
        SetThreadDesktop(HDESK(handle as *mut _)).unwrap();
        let hwnd = fixture(None);
        send.send(hwnd.0 as usize).unwrap();
        let _ = wait.recv();
        DestroyWindow(hwnd).unwrap();
    });
    let overlay = std::thread::spawn(move || unsafe {
        SetThreadDesktop(HDESK(handle as *mut _)).unwrap();
        let target = HWND(recv.recv().unwrap() as *mut _);
        let at = |x, y| WindowFromPoint(POINT { x, y });
        assert_eq!(at(50, 100), target);
        let paint = fixture(None);
        assert!(apply_ex_styles(paint, true));
        let _paint_child = fixture(Some(paint));
        let controls = fixture(None);
        assert!(apply_ex_styles(controls, false));
        let child = fixture(Some(controls));
        assert_eq!(at(50, 100), child);
        assert_eq!(
            at(150, 220),
            child,
            "without a shape, an empty area blocks the game"
        );
        let word = HitRegion {
            x: 40.25,
            y: 95.5,
            width: 30.5,
            height: 19.5,
        };
        let toolbar = HitRegion {
            x: 250.0,
            y: 8.0,
            width: 60.0,
            height: 32.0,
        };
        assert!(shape(
            controls,
            &[
                word,
                toolbar,
                HitRegion {
                    x: f32::NAN,
                    ..word
                }
            ]
        ));
        assert_eq!(at(50, 100), child);
        assert_eq!(at(255, 16), child);
        for (x, y) in [
            (39, 105),
            (71, 105),
            (50, 115),
            (50, 90),
            (150, 220),
            (200, 160),
        ] {
            assert_eq!(at(x, y), target, "game at {x},{y}");
        }
        assert!(shape(controls, &[]));
        assert_eq!(at(50, 100), target);
        DestroyWindow(controls).unwrap();
        DestroyWindow(paint).unwrap();
    });
    let outcome = overlay.join();
    drop(stop);
    game.join().unwrap();
    unsafe {
        CloseDesktop(desktop).unwrap();
    }
    outcome.unwrap();
}
