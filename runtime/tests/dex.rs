mod support;

use droidnest_runtime::DexFile;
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
#[ignore = "requires Airhand 1.0.3 in DROIDNEST_AIRHAND_APK"]
fn reads_parameter_types_from_real_airhand_dex() {
    let apk = std::env::var_os("DROIDNEST_AIRHAND_APK").expect("set DROIDNEST_AIRHAND_APK");
    let loaded = droidnest_runtime::load_apk_activity(std::path::Path::new(&apk))
        .expect("load real Airhand APK");
    let method = loaded
        .dex
        .find_class("Lc/h;")
        .and_then(|class| class.find_method("a"))
        .expect("find Airhand Compose helper");
    let reference = loaded
        .dex
        .method_reference(method.method_index)
        .expect("find Airhand helper reference");

    assert_eq!(reference.parameter_types, ["Lb/m;", "LU/b;"]);
}

#[test]
fn rejects_unaligned_class_interface_lists() {
    let mut dex = build_minimal_dex("LTest;", "Ljava/lang/Object;");
    let offset = u32::from_le_bytes(dex[0x64..0x68].try_into().unwrap()) as usize;
    dex[offset + 12..offset + 16].copy_from_slice(&1u32.to_le_bytes());
    assert!(DexFile::parse(&dex).is_err());
}
