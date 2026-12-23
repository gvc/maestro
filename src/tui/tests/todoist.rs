//! Tasks that are in Todoist, beside tasks in files.

use super::moves::err_line;
use super::*;
use crate::store::Backend;
use crate::testkit::todoist::Todoist;

#[test]
fn the_details_show_the_address_in_todoist() {
    let (_dir, mut s) = new_store();
    create(&s, &maestro(), "Write the README", Status::Todo);
    let hub = Todoist::new(&["P1"]);
    s.todoist = hub.client();
    let todoist = Project {
        backend: Backend::Todoist,
        todoist_project: "P1".into(),
        ..maestro()
    };
    let cfg = Config {
        projects: vec![todoist.clone(), workbench()],
        ..Config::default()
    };
    s.open_backends(&cfg);
    create(&s, &todoist, "Buy the domain", Status::Todo);

    let url = "https://app.todoist.com/app/task/T0001";
    let mut m = open(&s, &cfg, 80, 24);
    press(&mut m, &["down"]);
    assert_eq!(detail(&m)[1], format!("MAE-2 · ○ todo · maestro · {url}"));
    // The address is whole or not there.
    m.update(Msg::Size(60, 24));
    assert_eq!(detail(&m)[1], "MAE-2 · ○ todo · maestro · in Todoist");

    press(&mut m, &["P"]);
    assert_eq!(
        err_line(&m),
        "error: no other project keeps its tasks in Todoist"
    );
}
