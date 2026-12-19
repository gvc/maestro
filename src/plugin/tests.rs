//! Reading the plugins: the built-in ones, the user's, and the settings of `config.yml`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::*;

const MAESTRO: &str = "/opt/maestro tools/maestro";

/// Writes the plugin `name` of the user under the maestro home `home`.
fn add(home: &Path, name: &str, manifest: &str, rules: &str) {
    let dir = home.join(PLUGINS_DIR).join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(MANIFEST_FILE), manifest).unwrap();
    fs::write(dir.join(RULES_FILE), rules).unwrap();
}

fn manifest(key: &str) -> String {
    format!("key: {key}\nlabel: review\nverb: reviews\nhelp: launch to review\n")
}

fn load(home: &Path) -> Plugins {
    Plugins::load(Some(home), &BTreeMap::new())
}

fn off(names: &[&str]) -> BTreeMap<String, PluginSetting> {
    let off = PluginSetting { enabled: false };
    names
        .iter()
        .map(|n| ((*n).to_owned(), off.clone()))
        .collect()
}

fn names(plugins: &Plugins) -> Vec<&str> {
    plugins.iter().map(|p| p.name.as_str()).collect()
}

/// The one error of `plugins`.
fn error(plugins: &Plugins) -> &str {
    match plugins.errors() {
        [e] => e,
        errs => panic!("want one error, got {errs:?}"),
    }
}

#[test]
fn grilling_and_junji_are_built_in() {
    let plugins = Plugins::builtin();
    assert_eq!(plugins.errors(), [] as [String; 0]);
    assert_eq!(names(&plugins), ["grilling", "junji"]);
    let g = plugins.by_key("g").unwrap();
    let words = (g.label.as_str(), g.verb.as_str(), g.help.as_str());
    assert_eq!(words, ("grill", "grills", "launch to grill"));
    assert_eq!((g.skill.as_str(), g.dir.as_ref()), ("grilling", None));
    let j = plugins.by_key("J").unwrap();
    let words = (j.label.as_str(), j.verb.as_str(), j.help.as_str());
    assert_eq!(words, ("junji", "plans", "launch to plan"));
    assert_eq!(j.skill, "junji");
    assert_eq!(plugins.skills(), ["grilling", "junji"]);
}

/// The built-in rules are those that maestro had before plugins, byte for byte.
#[test]
fn the_built_in_rules_have_not_changed() {
    let plugins = Plugins::builtin();
    let rules = |name: &str| plugins.get(name).unwrap().rules("MAE-12", MAESTRO);
    assert_eq!(rules("grilling"), include_str!("testdata/grilling.txt"));
    assert_eq!(rules("junji"), include_str!("testdata/junji.txt"));
}

#[test]
fn rules_fill_the_placeholders() {
    let dir = tempfile::tempdir().unwrap();
    add(
        dir.path(),
        "review",
        &manifest("r"),
        "\n\nReview rules:\n- Run {{maestro}} waiting {{id}}.\n- {id} and {x} stay.\n\n\n",
    );
    let p = load(dir.path()).get("review").cloned().unwrap();
    assert_eq!(
        p.rules("MAE-3", "/usr/bin/maestro"),
        "\nReview rules:\n- Run /usr/bin/maestro waiting MAE-3.\n- {id} and {x} stay.\n"
    );
    assert_eq!(
        p.rules("MAE-3", MAESTRO),
        "\nReview rules:\n- Run '/opt/maestro tools/maestro' waiting MAE-3.\n- {id} and {x} stay.\n"
    );
}

#[test]
fn the_plugins_of_the_user_come_after_the_built_in_ones_by_name() {
    let dir = tempfile::tempdir().unwrap();
    add(dir.path(), "zed", &manifest("z"), "Z rules.");
    add(dir.path(), "audit", &manifest("A"), "A rules.");
    add(
        dir.path(),
        "review",
        &(manifest("r") + "skill: code-review\n"),
        "R rules.",
    );
    let plugins = load(dir.path());
    assert_eq!(plugins.errors(), [] as [String; 0]);
    assert_eq!(
        names(&plugins),
        ["grilling", "junji", "audit", "review", "zed"]
    );
    let review = plugins.by_key("r").unwrap();
    assert_eq!(
        review.dir.as_deref(),
        Some(&*dir.path().join("plugins/review"))
    );
    assert_eq!(plugins.skills(), ["code-review", "grilling", "junji"]);
}

#[test]
fn a_plugin_of_the_user_replaces_the_built_in_one_of_its_name() {
    let dir = tempfile::tempdir().unwrap();
    add(
        dir.path(),
        "grilling",
        "key: g\nlabel: grill\nverb: grills\nhelp: launch to grill\n",
        "My grilling rules for {{id}}.",
    );
    let plugins = load(dir.path());
    assert_eq!(names(&plugins), ["grilling", "junji"], "it keeps its place");
    let g = plugins.by_key("g").unwrap();
    assert_eq!(
        g.rules("MAE-1", MAESTRO),
        "\nMy grilling rules for MAE-1.\n"
    );
    assert_eq!(g.skill, "", "it needs no skill");
    assert_eq!(plugins.skills(), ["junji"]);
}

#[test]
fn a_bad_plugin_is_left_out_with_an_error() {
    let ok = manifest("r");
    let tests: [(&str, String, &str, &str); 9] = [
        ("yaml", "key: [r\n".into(), "R.", "plugin.yml: "),
        (
            "missing",
            "key: r\nlabel: x\nverb: y\n".into(),
            "R.",
            "missing field `help`",
        ),
        (
            "unknown",
            ok.clone() + "color: red\n",
            "R.",
            "unknown field `color`",
        ),
        (
            "long key",
            manifest("rr"),
            "R.",
            "key must be one character",
        ),
        (
            "two lines",
            "key: r\nlabel: \"a\\nb\"\nverb: y\nhelp: z\n".into(),
            "R.",
            "label must be one line of text",
        ),
        (
            "skill path",
            ok.clone() + "skill: ../x\n",
            "R.",
            "skill must be the name of a skill folder",
        ),
        (
            "placeholder",
            ok.clone(),
            "Run {{cli}}.",
            "unknown placeholder {{cli}}",
        ),
        ("unclosed", ok.clone(), "Run {{maestro.", "{{ without }}"),
        ("empty", ok.clone(), "\n  \n", "rules.md: no rules"),
    ];
    for (what, manifest, rules, want) in tests {
        let dir = tempfile::tempdir().unwrap();
        add(dir.path(), "review", &manifest, rules);
        let plugins = load(dir.path());
        assert_eq!(names(&plugins), ["grilling", "junji"], "{what}");
        let err = error(&plugins);
        assert!(err.starts_with("plugin review: "), "{what}: {err}");
        assert!(err.contains(want), "{what}: {err}");
    }

    let dir = tempfile::tempdir().unwrap();
    add(dir.path(), "review", &ok, "R.");
    fs::remove_file(dir.path().join("plugins/review/rules.md")).unwrap();
    let plugins = load(dir.path());
    let err = error(&plugins);
    assert!(err.contains("review/rules.md: no such file"), "{err}");
    assert_eq!(names(&plugins), ["grilling", "junji"]);
}

#[test]
fn a_bad_replacement_leaves_the_built_in_plugin() {
    let dir = tempfile::tempdir().unwrap();
    add(dir.path(), "junji", &manifest("J"), "Run {{nope}}.");
    let plugins = load(dir.path());
    assert!(error(&plugins).starts_with("plugin junji: "));
    let j = plugins.by_key("J").unwrap();
    assert_eq!((j.verb.as_str(), j.dir.as_ref()), ("plans", None));
}

#[test]
fn a_plugin_cannot_take_a_key_that_is_taken() {
    let dir = tempfile::tempdir().unwrap();
    add(dir.path(), "merge", &manifest("m"), "M.");
    add(dir.path(), "again", &manifest("g"), "G.");
    add(dir.path(), "review", &manifest("r"), "R.");
    add(dir.path(), "reread", &manifest("r"), "R.");
    let plugins = load(dir.path());
    assert_eq!(names(&plugins), ["grilling", "junji", "reread"]);
    assert_eq!(
        plugins.errors(),
        [
            "plugin again: key g is taken by plugin grilling",
            "plugin merge: key m is one of maestro's own",
            "plugin review: key r is taken by plugin reread",
        ]
    );
    assert_eq!(
        plugins.err().unwrap().to_string(),
        plugins.errors().join("\n")
    );
}

#[test]
fn config_turns_plugins_off() {
    let dir = tempfile::tempdir().unwrap();
    add(dir.path(), "junior", &manifest("J"), "J.");
    let plugins = load(dir.path());
    assert_eq!(names(&plugins), ["grilling", "junji"]);
    assert_eq!(
        error(&plugins),
        "plugin junior: key J is taken by plugin junji"
    );

    // A plugin that is off takes no key.
    let plugins = Plugins::load(Some(dir.path()), &off(&["junji"]));
    assert_eq!(plugins.errors(), [] as [String; 0]);
    assert_eq!(names(&plugins), ["grilling", "junior"]);
    assert_eq!(plugins.skills(), ["grilling"]);

    let plugins = Plugins::load(Some(dir.path()), &off(&["grilling", "junior", "junji"]));
    assert_eq!(
        (names(&plugins), plugins.errors()),
        (vec![], &[] as &[String])
    );
    assert!(plugins.skills().is_empty());

    let on = BTreeMap::from([("junji".to_owned(), PluginSetting::default())]);
    assert_eq!(names(&Plugins::load(None, &on)), ["grilling", "junji"]);
}

#[test]
fn config_cannot_name_a_plugin_that_is_not_there() {
    let dir = tempfile::tempdir().unwrap();
    add(dir.path(), "broken", "key: [", "B.");
    let plugins = Plugins::load(Some(dir.path()), &off(&["junij", "broken"]));
    assert_eq!(names(&plugins), ["grilling", "junji"]);
    assert_eq!(plugins.errors().len(), 2, "{:?}", plugins.errors());
    assert!(plugins.errors()[0].starts_with("plugin broken: "));
    assert_eq!(
        plugins.errors()[1],
        "config.yml: plugins: no plugin named junij"
    );
}

#[test]
fn only_folders_with_a_plugin_name_are_plugins() {
    let dir = tempfile::tempdir().unwrap();
    add(dir.path(), ".hidden", &manifest("h"), "H.");
    add(dir.path(), "-dash", &manifest("x"), "X.");
    fs::write(dir.path().join("plugins/README.md"), "notes").unwrap();
    let plugins = load(dir.path());
    assert_eq!(names(&plugins), ["grilling", "junji"]);
    let err = error(&plugins);
    assert!(
        err.starts_with("plugin ") && err.contains("plugins/-dash: the name must match"),
        "{err}"
    );
}

#[test]
fn a_home_without_plugins_has_the_built_in_ones() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load(dir.path()), Plugins::builtin());
    fs::write(dir.path().join(PLUGINS_DIR), "a file").unwrap();
    let plugins = load(dir.path());
    assert_eq!(names(&plugins), ["grilling", "junji"]);
    assert!(
        error(&plugins).starts_with("read "),
        "{:?}",
        plugins.errors()
    );
}
