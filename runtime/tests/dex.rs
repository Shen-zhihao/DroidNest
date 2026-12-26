mod support;

use std::path::Path;

use droidnest_runtime::{DexFile, load_apk_activity};
use support::build_minimal_dex;

#[test]
fn reads_classes_methods_and_code_items_from_minimal_dex() {
    let dex = build_minimal_dex("Lcom/example/MainActivity;", "Landroid/app/Activity;");

    let file = DexFile::parse(&dex).expect("parse minimal dex");

    assert_eq!(file.version, "035");
    assert_eq!(file.method_count, 2);
    let method_reference = file
        .method_reference(0)
        .expect("find constructor reference");
    assert_eq!(method_reference.return_type, "V");
    assert!(method_reference.parameter_types.is_empty());
    let class = file
        .find_class("Lcom/example/MainActivity;")
        .expect("find activity class");
    assert_eq!(class.superclass.as_deref(), Some("Landroid/app/Activity;"));
    assert_eq!(class.methods.len(), 2);
    assert_eq!(
        class
            .find_method("<init>")
            .unwrap()
            .code
            .as_ref()
            .unwrap()
            .instructions,
        [0x000e]
    );
    assert_eq!(
        class
            .find_method("onCreate")
            .unwrap()
            .code
            .as_ref()
            .unwrap()
            .instructions,
        [0x000e]
    );
}

#[test]
fn rejects_truncated_or_invalid_dex() {
    assert!(DexFile::parse(b"dex\n035\0").is_err());

    let mut dex = build_minimal_dex("Lcom/example/MainActivity;", "Landroid/app/Activity;");
    dex[0] = b'x';
    assert!(DexFile::parse(&dex).is_err());
}

#[test]
fn reads_parameter_types_from_real_airhand_dex() {
    let apk = Path::new(
        "/Users/shenzhihao/project/work/like-desk/src/airhand/android/app/build/outputs/apk/release/Airhand-1.0.3-release.apk",
    );
    let loaded = load_apk_activity(apk).expect("load real Airhand APK");
    let method = loaded
        .dex
        .find_class("Lc/h;")
        .and_then(|class| class.find_method("a"))
        .expect("find Airhand Compose helper");
    let reference = loaded
        .dex
        .method_reference(method.method_index)
        .expect("find Airhand helper reference");

    assert_eq!(reference.parameter_types.len(), 2);
    assert!(reference.parameter_types[0].starts_with('L'));
}
