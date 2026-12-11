//! Generate a Simulator app from the same checked registry as the Web host.

use super::{CHECKOUT, app_rust, command, write};
use serde_json::Value;
use std::{fs, path::Path};
use tertium_compiler::Project;

/// Build an iOS Simulator app. Device signing is a separate gate.
pub(crate) fn build(root: &Path, project: &Project, screens: &[Value]) -> Result<(), String> {
    // Refuse features that the first native host cannot deliver yet.
    let Some(bundle_id) = project.ios_bundle_id.as_deref() else {
        return Err("tertium.json needs ios.bundleId".into());
    };
    if !project.pages.iter().any(|page| page.route == "/") {
        return Err("the iOS build needs an index page at /".into());
    }
    if !project.controls.is_empty() {
        return Err("the iOS Simulator build does not yet support app control packages".into());
    }
    let apple_id = std::env::var("TERTIUM_APPLE_APPLICATION_IDENTIFIER").ok();
    let links = link_files(project, bundle_id, apple_id.as_deref())?;
    if !cfg!(target_os = "macos") {
        return Err("the iOS build needs macOS with Xcode".into());
    }
    let (target, arch) = match std::env::consts::ARCH {
        "x86_64" => ("x86_64-apple-ios", "x86_64"),
        "aarch64" => ("aarch64-apple-ios-sim", "arm64"),
        _ => return Err("unsupported iOS Simulator host architecture".into()),
    };
    let generated = root.join(".tertium");
    let ios = generated.join("hosts/ios");
    let xcode_project = "TertiumApp.xcodeproj";
    let checked = Path::new(CHECKOUT).join("hosts/ios");
    // Copy reusable host sources unchanged. Only the Rust registry is app-specific.
    for (source, output) in [
        ("Sources/GeneratedApp.swift", "GeneratedApp.swift"),
        ("Sources/NativeSession.swift", "NativeSession.swift"),
        ("Sources/SessionEvents.swift", "SessionEvents.swift"),
        ("Sources/TertiumControls.swift", "TertiumControls.swift"),
        ("Sources/HostRequests.swift", "HostRequests.swift"),
        ("Sources/NativeTheme.swift", "NativeTheme.swift"),
        ("Sources/PortfolioControls.swift", "PortfolioControls.swift"),
        ("bridge/tertium_ios.h", "tertium_ios.h"),
        (
            "Package.resolved",
            "TertiumApp.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved",
        ),
    ] {
        let source = checked.join(source);
        let bytes =
            fs::read_to_string(&source).map_err(|err| format!("{}: {err}", source.display()))?;
        write(&ios.join(output), &bytes)?;
    }
    write(
        &ios.join("tertium-catalog.json"),
        include_str!("../../../../catalogs/tertium/v1/catalog.json"),
    )?;
    write(
        &ios.join("tertium-drawer.json"),
        &serde_json::to_string(&project.drawer).map_err(|err| err.to_string())?,
    )?;
    write(
        &ios.join("tertium-theme.json"),
        &serde_json::to_string(&project.theme).map_err(|err| err.to_string())?,
    )?;
    write(
        &ios.join(xcode_project).join("project.pbxproj"),
        include_str!("../../templates/ios/project.pbxproj"),
    )?;
    app_rust(&generated, project, Some(screens))?;

    // Keep the native archive out of the host build and use the host's Simulator architecture.
    let cargo_dir = ios.join("rust");
    let cargo_dir = cargo_dir
        .to_str()
        .ok_or("The iOS build path must be UTF-8")?;
    command(
        root,
        "cargo",
        &[
            "rustc",
            "--locked",
            "--lib",
            "--release",
            "--target",
            target,
            "--target-dir",
            cargo_dir,
            "--crate-type",
            "staticlib",
        ],
    )?;
    let archive = format!("TERTIUM_RUST_ARCHIVE={cargo_dir}/{target}/release/libtertium_app.a");
    let bundle = format!("PRODUCT_BUNDLE_IDENTIFIER={bundle_id}");
    let display_name = format!("INFOPLIST_KEY_CFBundleDisplayName={}", project.name);
    let arch = format!("ARCHS={arch}");
    command(
        &ios,
        "xcodebuild",
        &[
            "-project",
            xcode_project,
            "-scheme",
            "TertiumApp",
            "-configuration",
            "Debug",
            "-destination",
            "generic/platform=iOS Simulator",
            "-derivedDataPath",
            "build",
            "-jobs",
            "2",
            "-onlyUsePackageVersionsFromResolvedFile",
            "-skipPackagePluginValidation",
            "-skipMacroValidation",
            &archive,
            &bundle,
            &display_name,
            &arch,
            "build",
        ],
    )?;
    let product = ios.join("build/Build/Products/Debug-iphonesimulator/TertiumApp.app");
    let dist = root.join("dist/ios/TertiumApp.app");
    if dist.exists() {
        fs::remove_dir_all(&dist).map_err(|err| format!("{}: {err}", dist.display()))?;
    }
    let product = product
        .to_str()
        .ok_or("The iOS product path must be UTF-8")?;
    let dist = dist.to_str().ok_or("The iOS output path must be UTF-8")?;
    command(root, "ditto", &[product, dist])?;
    let entitlement = ios.join("TertiumApp.entitlements");
    let association = root.join("dist/ios/.well-known/apple-app-site-association");
    if let Some((plist, aasa)) = links {
        // Export signing and hosting inputs. Simulator builds do not exercise association.
        write(&entitlement, &plist)?;
        write(&association, &aasa)?;
    } else {
        for file in [&entitlement, &association] {
            if let Err(err) = fs::remove_file(file)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                return Err(format!("{}: {err}", file.display()));
            }
        }
    }
    println!("iOS Simulator app: dist/ios/TertiumApp.app");
    Ok(())
}

// Produce only the associated-domain declaration and the site's Apple association file.
fn link_files(
    project: &Project,
    bundle: &str,
    apple_id: Option<&str>,
) -> Result<Option<(String, String)>, String> {
    let Some(origin) = project.link_origin.as_deref() else {
        return Ok(None);
    };
    let error = || {
        format!(
            "{}: iOS links need TERTIUM_APPLE_APPLICATION_IDENTIFIER in TEAMID.{bundle} form",
            project.root.join("tertium.json").display()
        )
    };
    let id = apple_id.ok_or_else(error)?;
    let (team, suffix) = id.split_once('.').ok_or_else(error)?;
    if suffix != bundle
        || team.len() != 10
        || !team
            .bytes()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
    {
        return Err(error());
    }
    let domain = origin
        .strip_prefix("https://")
        .unwrap_or("")
        .trim_end_matches('/');
    if !domain.contains('.')
        || !domain
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'-'))
    {
        return Err(format!(
            "{}: iOS links need an HTTPS domain without a port",
            project.root.join("tertium.json").display()
        ));
    }
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>com.apple.developer.associated-domains</key><array><string>applinks:{domain}</string></array></dict></plist>\n"
    );
    let components: Vec<_> = project
        .pages
        .iter()
        .map(|page| {
            let path = page
                .route
                .split('/')
                .map(|segment| {
                    if segment.starts_with('[') {
                        "*"
                    } else {
                        segment
                    }
                })
                .collect::<Vec<_>>()
                .join("/");
            serde_json::json!({"/": path})
        })
        .collect();
    let aasa =
        serde_json::json!({"applinks": {"details": [{"appIDs": [id], "components": components}]}});
    Ok(Some((
        plist,
        serde_json::to_string_pretty(&aasa).map_err(|err| err.to_string())?,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_link_files_from_checked_routes_and_team_id() {
        // This checks file contents, not association with an installed app.
        let root = std::env::temp_dir().join(format!("ttm-ios-links-{}", std::process::id()));
        let page = root.join("app/approvals");
        fs::create_dir_all(&page).unwrap();
        fs::write(page.join("[requestId].t.json"), "{}").unwrap();
        fs::write(page.join("[requestId].t.rs"), "").unwrap();
        fs::write(root.join("tertium.json"), r#"{"name":"Links","targets":["ios"],"ios":{"bundleId":"org.tertium.links"},"links":{"origin":"https://approvals.example.com"}}"#).unwrap();
        let project = tertium_compiler::discover(&root).unwrap();
        let bundle = "org.tertium.links";
        assert!(
            link_files(&project, bundle, None)
                .unwrap_err()
                .contains("tertium.json")
        );
        assert!(link_files(&project, bundle, Some("ABCDE12345.wrong.bundle")).is_err());
        let (plist, json) = link_files(&project, bundle, Some("ABCDE12345.org.tertium.links"))
            .unwrap()
            .unwrap();
        assert!(plist.contains("applinks:approvals.example.com"));
        let json: Value = serde_json::from_str(&json).unwrap();
        let details = &json["applinks"]["details"][0];
        assert_eq!(details["appIDs"][0], "ABCDE12345.org.tertium.links");
        assert_eq!(details["components"][0]["/"], "/approvals/*");
        fs::remove_dir_all(root).unwrap();
    }
}
