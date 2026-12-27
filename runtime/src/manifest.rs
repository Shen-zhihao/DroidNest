use std::collections::HashSet;

use crate::axml::{AttributeValue, XmlAttribute, XmlElement, parse_elements};

const RESOURCE_ID_NAME: u32 = 0x0101_0003;
const RESOURCE_ID_VERSION_CODE: u32 = 0x0101_021b;
const RESOURCE_ID_VERSION_NAME: u32 = 0x0101_021c;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ManifestInfo {
    pub package_name: String,
    pub version_code: Option<i64>,
    pub version_name: Option<String>,
    pub permissions: Vec<String>,
    pub launch_activity: Option<String>,
    pub application_class: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ManifestError {
    Invalid(String),
    PackageNameMissing,
}

pub(crate) fn parse_manifest(data: &[u8]) -> Result<ManifestInfo, ManifestError> {
    let elements = parse_elements(data).map_err(ManifestError::Invalid)?;
    let manifest = elements
        .iter()
        .find(|element| element.name == "manifest")
        .ok_or_else(|| ManifestError::Invalid("manifest element is missing".to_string()))?;

    let package_name = find_attribute(manifest, "package", None)
        .and_then(attribute_string)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or(ManifestError::PackageNameMissing)?;

    let version_code = find_attribute(manifest, "versionCode", Some(RESOURCE_ID_VERSION_CODE))
        .and_then(|attribute| match &attribute.value {
            AttributeValue::Integer(value) => Some(*value),
            _ => None,
        });

    let version_name = find_attribute(manifest, "versionName", Some(RESOURCE_ID_VERSION_NAME))
        .and_then(|attribute| match &attribute.value {
            AttributeValue::String(value) if !value.is_empty() => Some(value.clone()),
            _ => None,
        });

    let mut permissions = Vec::new();
    let mut seen_permissions = HashSet::new();
    for element in &elements {
        if !matches!(
            element.name.as_str(),
            "uses-permission" | "uses-permission-sdk-23" | "uses-permission-sdk-m"
        ) {
            continue;
        }
        let Some(permission) = find_attribute(element, "name", Some(RESOURCE_ID_NAME))
            .and_then(attribute_string)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        if seen_permissions.insert(permission.clone()) {
            permissions.push(permission);
        }
    }

    let application_class = elements
        .iter()
        .find(|e| e.name == "application" && e.depth == manifest.depth + 1)
        .and_then(|e| find_attribute(e, "name", Some(RESOURCE_ID_NAME)))
        .map(|attr| {
            attribute_string(attr)
                .and_then(|raw| resolve_component_name(&package_name, &raw))
                .ok_or_else(|| ManifestError::Invalid("invalid application class name".into()))
        })
        .transpose()?;
    let launch_activity = find_launch_activity(&elements, &package_name);

    Ok(ManifestInfo {
        package_name,
        version_code,
        version_name,
        permissions,
        launch_activity,
        application_class,
    })
}

fn find_launch_activity(elements: &[XmlElement], package_name: &str) -> Option<String> {
    let mut first_activity = None;
    let mut index = 0;
    while index < elements.len() {
        let element = &elements[index];
        if element.name != "activity" {
            index += 1;
            continue;
        }

        let Some(raw_name) =
            find_attribute(element, "name", Some(RESOURCE_ID_NAME)).and_then(attribute_string)
        else {
            index += 1;
            continue;
        };
        let Some(activity_name) = resolve_component_name(package_name, &raw_name) else {
            index += 1;
            continue;
        };
        if first_activity.is_none() {
            first_activity = Some(activity_name.clone());
        }

        let activity_depth = element.depth;
        let mut has_main_action = false;
        let mut has_launcher_category = false;
        let mut descendant_index = index + 1;
        while descendant_index < elements.len() {
            let descendant = &elements[descendant_index];
            if descendant.depth <= activity_depth {
                break;
            }
            if descendant.name == "action" {
                has_main_action |= has_attribute_value(descendant, "android.intent.action.MAIN");
            } else if descendant.name == "category" {
                has_launcher_category |=
                    has_attribute_value(descendant, "android.intent.category.LAUNCHER");
            }
            descendant_index += 1;
        }
        if has_main_action && has_launcher_category {
            return Some(activity_name);
        }
        index = descendant_index;
    }
    first_activity
}

fn has_attribute_value(element: &XmlElement, expected: &str) -> bool {
    element
        .attributes
        .iter()
        .any(|attribute| attribute_string(attribute).as_deref() == Some(expected))
}

fn resolve_component_name(package_name: &str, raw_name: &str) -> Option<String> {
    let raw_name = raw_name.trim();
    if raw_name.is_empty() {
        return None;
    }
    if raw_name.starts_with('.') {
        return Some(format!("{package_name}{raw_name}"));
    }
    if raw_name.contains('.') {
        return Some(raw_name.to_string());
    }
    Some(format!("{package_name}.{raw_name}"))
}

fn find_attribute<'a>(
    element: &'a XmlElement,
    name: &str,
    resource_id: Option<u32>,
) -> Option<&'a XmlAttribute> {
    if let Some(resource_id) = resource_id
        && let Some(attribute) = element
            .attributes
            .iter()
            .find(|attribute| attribute.resource_id == Some(resource_id))
    {
        return Some(attribute);
    }
    element
        .attributes
        .iter()
        .find(|attribute| attribute.name.as_deref() == Some(name))
}

fn attribute_string(attribute: &XmlAttribute) -> Option<String> {
    match &attribute.value {
        AttributeValue::String(value) => Some(value.clone()),
        _ => None,
    }
}
