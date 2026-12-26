mod support;

use std::fs;

use droidnest_runtime::{ApkInfo, InspectionError, inspect_apk};
use support::{
    ATTR_NAME, ATTR_VERSION_CODE, ATTR_VERSION_NAME, Attr, Element, TempDir, application_element,
    build_axml, manifest_element, permission_element, write_zip,
};

fn sample_manifest() -> Vec<u8> {
    let elements = vec![
        manifest_element("com.example.notes", Some(42), Some("1.2.3")),
        permission_element("uses-permission", "android.permission.INTERNET"),
        permission_element("uses-permission", "android.permission.CAMERA"),
        permission_element("uses-permission", "android.permission.INTERNET"),
        permission_element("uses-permission-sdk-23", "android.permission.READ_CONTACTS"),
        Element::new(
            "uses-permission",
            vec![Attr::plain_string("description", "missing name is ignored")],
        ),
        application_element(),
    ];
    build_axml(&elements, true)
}

fn write_sample_apk(directory: &TempDir, name: &str) -> std::path::PathBuf {
    let manifest = sample_manifest();
    let path = directory.join(name);
    write_zip(
        &path,
        &[
            ("AndroidManifest.xml", &manifest),
            ("classes.dex", b"dex\n035\0"),
            ("lib/arm64-v8a/libnotes.so", b"arm64"),
            ("lib/arm64-v8a/libhelper.so", b"arm64-helper"),
            ("lib/armeabi-v7a/libnotes.so", b"arm"),
            ("lib/x86_64/libnotes.so", b"x86_64"),
            ("lib/armeabi-v7a/README.txt", b"not native code"),
            (
                "lib/armeabi-v7a/nested/libnotes.so",
                b"not a direct abi entry",
            ),
            ("lib/riscv64/", b""),
        ],
        true,
    );
    path
}

#[test]
fn inspects_package_version_abis_and_permissions() {
    let directory = TempDir::new();
    let path = write_sample_apk(&directory, "notes.apk");

    let info = inspect_apk(&path).expect("inspect fixture apk");

    assert_eq!(
        info,
        ApkInfo {
            package_name: "com.example.notes".to_string(),
            version_code: Some(42),
            version_name: Some("1.2.3".to_string()),
            abis: vec![
                "arm64-v8a".to_string(),
                "armeabi-v7a".to_string(),
                "x86_64".to_string(),
            ],
            permissions: vec![
                "android.permission.INTERNET".to_string(),
                "android.permission.CAMERA".to_string(),
                "android.permission.READ_CONTACTS".to_string(),
            ],
        }
    );
}

#[test]
fn inspects_utf16_string_pool_manifest() {
    let directory = TempDir::new();
    let manifest = build_axml(
        &[
            manifest_element("com.example.utf16", Some(7), Some("2.0")),
            permission_element("uses-permission", "android.permission.RECORD_AUDIO"),
        ],
        false,
    );
    let path = directory.join("utf16.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], false);

    let info = inspect_apk(&path).expect("inspect utf16 manifest");

    assert_eq!(info.package_name, "com.example.utf16");
    assert_eq!(info.version_code, Some(7));
    assert_eq!(info.version_name.as_deref(), Some("2.0"));
    assert_eq!(
        info.permissions,
        vec!["android.permission.RECORD_AUDIO".to_string()]
    );
}

#[test]
fn resolves_resource_ids_when_attribute_names_are_removed() {
    let directory = TempDir::new();
    let manifest = build_axml(
        &[
            Element::new(
                "manifest",
                vec![
                    Attr::plain_string("package", "com.example.obfuscated"),
                    Attr::hidden_android_int(ATTR_VERSION_CODE, 99),
                    Attr::hidden_android_string(ATTR_VERSION_NAME, "9.9"),
                ],
            ),
            Element::new(
                "uses-permission",
                vec![Attr::hidden_android_string(
                    ATTR_NAME,
                    "android.permission.POST_NOTIFICATIONS",
                )],
            ),
        ],
        true,
    );
    let path = directory.join("obfuscated.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);

    let info = inspect_apk(&path).expect("inspect manifest with removed attribute names");

    assert_eq!(info.package_name, "com.example.obfuscated");
    assert_eq!(info.version_code, Some(99));
    assert_eq!(info.version_name.as_deref(), Some("9.9"));
    assert_eq!(
        info.permissions,
        vec!["android.permission.POST_NOTIFICATIONS".to_string()]
    );
}

#[test]
fn reports_missing_optional_fields_without_inventing_values() {
    let directory = TempDir::new();
    let manifest = build_axml(&[manifest_element("com.example.minimal", None, None)], true);
    let path = directory.join("minimal.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);

    let info = inspect_apk(&path).expect("inspect minimal manifest");

    assert_eq!(info.package_name, "com.example.minimal");
    assert_eq!(info.version_code, None);
    assert_eq!(info.version_name, None);
    assert!(info.abis.is_empty());
    assert!(info.permissions.is_empty());
}

#[test]
fn leaves_unresolvable_version_name_reference_as_none() {
    let directory = TempDir::new();
    let manifest = build_axml(
        &[Element::new(
            "manifest",
            vec![
                Attr::plain_string("package", "com.example.reference"),
                Attr::android_reference("versionName", ATTR_VERSION_NAME, 0x7f0e0001),
            ],
        )],
        true,
    );
    let path = directory.join("reference.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);

    let info = inspect_apk(&path).expect("inspect reference version name");

    assert_eq!(info.version_name, None);
}

#[test]
fn rejects_non_apk_package_kinds() {
    let directory = TempDir::new();
    let path = write_sample_apk(&directory, "bundle.xapk");

    assert_eq!(
        inspect_apk(&path),
        Err(InspectionError::UnsupportedPackageKind)
    );
    assert_eq!(
        inspect_apk(&directory.join("archive.zip")),
        Err(InspectionError::UnsupportedPackageKind)
    );
}

#[test]
fn rejects_missing_and_non_regular_files() {
    let directory = TempDir::new();
    assert_eq!(
        inspect_apk(&directory.join("missing.apk")),
        Err(InspectionError::PackageNotFound)
    );

    let folder = directory.join("folder.apk");
    fs::create_dir(&folder).expect("create apk directory");
    assert_eq!(inspect_apk(&folder), Err(InspectionError::NotRegularFile));
}

#[test]
fn rejects_non_zip_archive() {
    let directory = TempDir::new();
    let path = directory.join("broken.apk");
    fs::write(&path, b"not a zip archive").expect("write broken apk");

    assert_eq!(inspect_apk(&path), Err(InspectionError::NotZipArchive));
}

#[test]
fn reports_missing_manifest_entry() {
    let directory = TempDir::new();
    let path = directory.join("no-manifest.apk");
    write_zip(&path, &[("classes.dex", b"dex")], true);

    assert_eq!(inspect_apk(&path), Err(InspectionError::ManifestMissing));
}

#[test]
fn reports_unparseable_manifest() {
    let directory = TempDir::new();
    let path = directory.join("text-manifest.apk");
    write_zip(
        &path,
        &[(
            "AndroidManifest.xml",
            b"<manifest package=\"com.example\" />",
        )],
        true,
    );

    assert!(matches!(
        inspect_apk(&path),
        Err(InspectionError::ManifestInvalid(_))
    ));
}

#[test]
fn reports_missing_package_name() {
    let directory = TempDir::new();
    let manifest = build_axml(&[Element::new("manifest", Vec::new())], true);
    let path = directory.join("no-package.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);

    assert_eq!(inspect_apk(&path), Err(InspectionError::PackageNameMissing));
}

#[test]
fn reports_invalid_manifest_without_manifest_element() {
    let directory = TempDir::new();
    let manifest = build_axml(&[application_element()], true);
    let path = directory.join("no-manifest-element.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);

    assert!(matches!(
        inspect_apk(&path),
        Err(InspectionError::ManifestInvalid(_))
    ));
}

#[test]
fn reports_blank_package_name() {
    let directory = TempDir::new();
    let manifest = build_axml(&[manifest_element("   ", None, None)], true);
    let path = directory.join("blank-package.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);

    assert_eq!(inspect_apk(&path), Err(InspectionError::PackageNameMissing));
}

#[test]
fn inspects_long_utf8_string_values() {
    let directory = TempDir::new();
    let long_version_name = format!("1.{}", "a".repeat(200));
    let manifest = build_axml(
        &[manifest_element(
            "com.example.long",
            Some(5),
            Some(&long_version_name),
        )],
        true,
    );
    let path = directory.join("long-utf8.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);

    let info = inspect_apk(&path).expect("inspect long utf8 manifest");

    assert_eq!(
        info.version_name.as_deref(),
        Some(long_version_name.as_str())
    );
    assert_eq!(info.permissions, Vec::<String>::new());
}

#[test]
fn inspects_long_utf16_string_values_with_extended_length() {
    let directory = TempDir::new();
    let long_version_name = "v".repeat(33_000);
    let manifest = build_axml(
        &[manifest_element(
            "com.example.long16",
            Some(6),
            Some(&long_version_name),
        )],
        false,
    );
    let path = directory.join("long-utf16.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);

    let info = inspect_apk(&path).expect("inspect long utf16 manifest");

    assert_eq!(
        info.version_name.as_deref(),
        Some(long_version_name.as_str())
    );
}

#[test]
fn reports_corrupted_manifest_compression_stream() {
    let directory = TempDir::new();
    let manifest = sample_manifest();
    let path = directory.join("corrupted.apk");
    write_zip(&path, &[("AndroidManifest.xml", &manifest)], true);
    let mut bytes = fs::read(&path).expect("read fixture zip");
    let local_header_and_name = 30 + "AndroidManifest.xml".len();
    let data_offset = local_header_and_name + 4;
    bytes[data_offset] ^= 0xff;
    fs::write(&path, bytes).expect("write corrupted fixture zip");

    assert_eq!(inspect_apk(&path), Err(InspectionError::ManifestUnreadable));
}

#[test]
fn reports_manifest_size_limit_before_parsing() {
    let directory = TempDir::new();
    let oversized_manifest = vec![0u8; 8 * 1024 * 1024 + 1];
    let path = directory.join("oversized.apk");
    write_zip(&path, &[("AndroidManifest.xml", &oversized_manifest)], true);

    assert_eq!(inspect_apk(&path), Err(InspectionError::ManifestTooLarge));
}

#[test]
fn never_panics_on_truncated_manifests() {
    let directory = TempDir::new();
    let manifest = sample_manifest();
    let cut_points = [
        0usize,
        1,
        2,
        3,
        4,
        5,
        7,
        8,
        9,
        15,
        16,
        20,
        28,
        31,
        32,
        40,
        64,
        manifest.len().saturating_sub(4),
        manifest.len().saturating_sub(1),
    ];
    for (index, cut_point) in cut_points.iter().enumerate() {
        let path = directory.join(&format!("truncated-{index}.apk"));
        write_zip(
            &path,
            &[("AndroidManifest.xml", &manifest[..*cut_point])],
            true,
        );
        let result = inspect_apk(&path);
        assert!(
            matches!(result, Err(InspectionError::ManifestInvalid(_))),
            "truncation at {cut_point} produced {result:?}"
        );
    }
}

#[test]
fn exposes_stable_error_codes() {
    assert_eq!(
        InspectionError::UnsupportedPackageKind.code(),
        "unsupported_package_kind"
    );
    assert_eq!(InspectionError::PackageNotFound.code(), "package_not_found");
    assert_eq!(InspectionError::NotRegularFile.code(), "not_regular_file");
    assert_eq!(InspectionError::NotZipArchive.code(), "not_zip_archive");
    assert_eq!(InspectionError::ManifestMissing.code(), "manifest_missing");
    assert_eq!(
        InspectionError::ManifestTooLarge.code(),
        "manifest_too_large"
    );
    assert_eq!(
        InspectionError::ManifestUnreadable.code(),
        "manifest_unreadable"
    );
    assert_eq!(
        InspectionError::ManifestInvalid("detail".to_string()).code(),
        "manifest_invalid"
    );
    assert_eq!(
        InspectionError::PackageNameMissing.code(),
        "package_name_missing"
    );
    assert_eq!(InspectionError::Io("detail".to_string()).code(), "io_error");
}
