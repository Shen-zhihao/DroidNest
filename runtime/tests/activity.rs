mod support;

use droidnest_runtime::{
    ActivityLifecycle, ActivityState, BasicView, interpret_activity_on_create, load_apk_activity,
};
use support::{
    Attr, Element, TempDir, build_axml, build_minimal_view_dex, manifest_element, write_zip,
};

#[test]
fn resolves_launch_activity_and_runs_minimal_lifecycle() {
    let directory = TempDir::new();
    let manifest = build_axml(
        &[
            manifest_element("com.example.activity", None, None),
            Element::at_depth("application", Vec::new(), 1),
            Element::at_depth(
                "activity",
                vec![Attr::android_string(
                    "name",
                    support::ATTR_NAME,
                    ".MainActivity",
                )],
                2,
            ),
            Element::at_depth("intent-filter", Vec::new(), 3),
            Element::at_depth(
                "action",
                vec![Attr::android_string(
                    "name",
                    support::ATTR_NAME,
                    "android.intent.action.MAIN",
                )],
                4,
            ),
            Element::at_depth(
                "category",
                vec![Attr::android_string(
                    "name",
                    support::ATTR_NAME,
                    "android.intent.category.LAUNCHER",
                )],
                4,
            ),
        ],
        true,
    );
    let dex = build_minimal_view_dex(
        "Lcom/example/activity/MainActivity;",
        "Landroid/app/Activity;",
    );
    let apk = directory.join("activity.apk");
    write_zip(
        &apk,
        &[("AndroidManifest.xml", &manifest), ("classes.dex", &dex)],
        true,
    );

    let loaded = load_apk_activity(&apk).expect("load launch activity");
    assert_eq!(loaded.class_name, "com.example.activity.MainActivity");
    assert_eq!(loaded.dex_version, "035");
    assert_eq!(loaded.declared_method_count, 2);
    assert_eq!(loaded.on_create_code_units, Some(30));
    let execution = interpret_activity_on_create(&loaded.dex, &loaded.class_name)
        .expect("interpret Activity onCreate");
    assert_eq!(execution.executed_instructions, 15);
    assert_eq!(
        execution.root_view,
        BasicView::Column {
            children: vec![
                BasicView::text("Hello from DroidNest"),
                BasicView::Button {
                    text: "Tap me".to_string(),
                },
            ],
            spacing: 12,
            padding: 20,
        }
    );

    let mut lifecycle = ActivityLifecycle::new(loaded.class_name);
    assert_eq!(lifecycle.state(), ActivityState::Loaded);
    assert_eq!(
        lifecycle.start().expect("start activity"),
        vec![
            ActivityState::Created,
            ActivityState::Started,
            ActivityState::Resumed
        ]
    );
    assert_eq!(lifecycle.state(), ActivityState::Resumed);
    assert_eq!(
        lifecycle.stop().expect("stop activity"),
        vec![
            ActivityState::Paused,
            ActivityState::Stopped,
            ActivityState::Destroyed
        ]
    );
    assert_eq!(lifecycle.state(), ActivityState::Destroyed);
}
