use super::*;

fn line(command: &str) -> Result<Value> {
    preview(&json!({"command": command}))
}

#[test]
fn unknown_command_is_a_refusal_with_a_read_only_diagnostic() {
    let plan = line("/give steam_1 PalSphere 10").unwrap();
    for output in [
        "Unknown command",
        "ERROR: Command not found",
        r#"{"Error":"Unknown command"}"#,
    ] {
        let result = reply(&plan, output);
        assert_eq!(result["rcon_command"], "give steam_1 PalSphere 10");
        assert_eq!(result["output"], output);
        assert_eq!(result["result"], "rejected");
        assert_eq!(result["success"], false);
        assert_eq!(result["ok"], false);
        assert_eq!(result["error"]["code"], "unknown_command");
        assert!(
            result["error"]["message"]
                .as_str()
                .unwrap()
                .contains("getrconcmds")
        );
    }
    let diagnostic = reply(&line("getrconcmds").unwrap(), "Unknown command");
    assert!(
        !diagnostic["error"]["message"]
            .as_str()
            .unwrap()
            .contains("getrconcmds")
    );
    assert_eq!(reply(&plan, "OK")["result"], "reply");
    assert_eq!(reply(&plan, "")["result"], "empty");
}

#[test]
fn every_rcon_form_builds_and_round_trips() {
    let samples = json!({
        "player":"steam_1", "target":"gdk_2", "item":"Money","items":[{"item":"Money","amount":2}],
        "ip":"127.0.0.1","message":"two words","hour":"night","type":"msg","setting":"PalDeathPenaltyTime","operation":"get",
        "boss":"all","x":0,"y":-24.5,"z":2,"location":"Hill of Beginnings","amount":10,"current_xp":0,"level":3,
        "nickname":"new name","relic":"CapturePower","pal":"WeaselDragon","npc":"Ambassador01","template":"A",
        "summon":"B","egg":"PalEgg_Ice_01","filter":"Level>10 Limit 1","tech":"AIcore"
    });
    for spec in &CATALOG.commands {
        if !spec.rcon {
            assert!(line(&spec.name).is_err());
            continue;
        }
        for form in &spec.forms {
            let args: Args = form
                .iter()
                .filter(|k| !k.ends_with('?'))
                .map(|k| (k.clone(), samples[k].clone()))
                .collect();
            let built = preview(&json!({"name":spec.name,"args":args}))
                .unwrap_or_else(|e| panic!("{}: {e}", spec.name));
            let raw = built["command"].as_str().unwrap();
            assert_eq!(line(raw).unwrap()["command"], raw);
            let wire = built["rcon_command"].as_str().unwrap();
            assert!(!wire.starts_with('/'));
            assert_eq!(line(wire).unwrap()["rcon_command"], wire);
        }
    }
}

#[test]
fn rcon_previews_expose_the_resolved_verb_and_preserve_custom_commands() {
    for (input, expected) in [
        (
            "/givepal steam_1 Chillet 25",
            "givepal steam_1 WeaselDragon 25",
        ),
        ("/give steam_1 Pal Sphere 10", "give steam_1 PalSphere 10"),
        ("level steam_1 3 65", "give_exp steam_1 135"),
        ("/getrconcmds", "getrconcmds"),
        ("/Broadcast use /help", "Broadcast use /help"),
        ("ShowPlayers", "ShowPlayers"),
    ] {
        assert_eq!(line(input).unwrap()["rcon_command"], expected);
    }
}

#[test]
fn commands_resolve_labels_and_preserve_ids_and_free_text() {
    assert_eq!(
        preview(
            &json!({"name":"/Give", "args":{"player":"steam_1","item":"Gold Coin","amount":12}})
        )
        .unwrap()["command"],
        "/give steam_1 Money 12"
    );
    assert_eq!(
        line("givepal steam_1 Chillet 20").unwrap()["command"],
        "/givepal steam_1 WeaselDragon 20"
    );
    assert_eq!(
        line("/giveitems steam_1 Money:50 Sword Mod_2:4").unwrap()["args"]["items"][2]["amount"],
        "4"
    );
    assert_eq!(
        line("SEND msg steam_1 hello  players 👋").unwrap()["command"],
        "/send msg steam_1 hello  players 👋"
    );
    assert_eq!(
        line("/givestats steam_1 -5").unwrap()["command"],
        "/givestats steam_1 -5"
    );
    assert_eq!(
        line(" /DELITEMS steam_1 Money:50 ").unwrap()["destructive"],
        true
    );
    assert_eq!(
        line("/setting list xp").unwrap()["command"],
        "/setting list xp"
    );
    assert_eq!(line("/custom arg").unwrap()["known"], false);
}

#[test]
fn bundle_names_are_grouped_only_with_quotes() {
    let raw = r#"/giveitems steam_1 "Gold Coin":10 "Mushroom Cake" Mushroom Cake:2"#;
    let preview = line(raw).unwrap();
    let command = preview["command"].as_str().unwrap();
    assert_eq!(
        command,
        "/giveitems steam_1 Money:10 Cake02 Mushroom Cake:2"
    );
    assert_eq!(line(command).unwrap()["command"], command);
    assert_eq!(preview["args"]["items"][1]["item"], "Mushroom Cake");
    let implant = line(r#"delitems steam_1 "Implant: Healing Coach":3"#).unwrap();
    assert_eq!(
        implant["command"],
        "/delitems steam_1 PalPassiveSkillChange_AutoHPRegeneRate_Passive:3"
    );
    assert_eq!(implant["destructive"], true);
    for bad in [
        r#""Gold Coin:2"#,
        r#""Gold Coin"2"#,
        r#""Gold Coin":"#,
        r#""Gold Coin":0"#,
    ] {
        assert!(line(&format!("giveitems steam_1 {bad}")).is_err());
    }
}

#[test]
fn level_uses_total_xp_and_teleport_uses_map_coordinates() {
    assert_eq!(
        line("level gdk_1 3 65").unwrap()["command"],
        "/give_exp gdk_1 135"
    );
    assert_eq!(
        preview(&json!({"name":"tp","args":{"player":"gdk_1","location":"FTPoint23"}})).unwrap()["command"],
        "/tp gdk_1 240 -512"
    );
    assert_eq!(line("/tp steam_1 gdk_2").unwrap()["variant"], 0);
    assert_eq!(line("/tp steam_1 0 -22.5").unwrap()["variant"], 1);
    assert_eq!(
        line("/tp steam_1 0 -22.5 0").unwrap()["command"],
        "/tp steam_1 0 -22.5 0"
    );
    let found = search(&HashMap::from([
        ("kind".into(), "pal".into()),
        ("q".into(), "chillet".into()),
        ("limit".into(), "1".into()),
    ]))
    .unwrap();
    assert_eq!(found["results"][0]["id"], "WeaselDragon");
    assert!(found["total"].as_u64().unwrap() >= 2);
}

#[test]
fn incomplete_ambiguous_and_invalid_commands_fail_closed() {
    for raw in [
        "",
        "/tp home",
        "tp 42 -1 0",
        "tp steam_1 1",
        "tp steam_1 nan 1",
        "tp steam_1 inf 2",
        "/give steam_1",
        "/give steam_1 Money 0",
        "giveitems steam_1 Money:-1",
        "giveitems steam_1 Money:",
        "/level steam_1 101 0",
        "/level steam_1 2 51",
        "givepal steam_1 Chillet 0",
        "givepal steam_1 Chillet 256",
        "give steam_1 \"Gold Coin 2",
        "give steam_1 \"Gold Coin\"9",
        "tp steam_1 \"not a location\"",
        "/give_exp steam_1 -2",
        "/version extra",
        "/giveme Money",
        "give steam_1 Money\n",
        "/findunusedbases kill next",
        "settime 24",
        "setting X set",
        "setting X get 1",
        "spawnpal Anubis 30",
        "/adminlogin hi",
    ] {
        assert!(line(raw).is_err(), "{raw}");
    }
    for body in [
        json!({"name":"tp","args":{"player":"steam_1","x":1,"target":"gdk_1"}}),
        json!({"name":"give","args":{"player":"steam_1","item":"Attack Pendant"}}),
        json!({"name":"give","args":{"player":"steam_1","item":"Sword","amount":null}}),
        json!({"name":"give","args":{"player":"steam_1","item":"Sword","ammount":12}}),
        json!({"name":"version","command":"version"}),
        json!({"command":"version","confirm":"yes"}),
        json!({"name":"give","args":{"player":76561198000000000u64,"item":"Sword"}}),
        json!({"name":"alert","args":{"message":"text\n/give"}}),
    ] {
        assert!(preview(&body).is_err(), "{body}");
    }
    assert!(line(&format!("alert {}", "🙂".repeat(250))).is_err());
}

#[test]
fn pasted_display_names_with_spaces_and_quotes() {
    for raw in ["give steam_1 Gold Coin 25", "give steam_1 \"Gold Coin\" 25"] {
        assert_eq!(line(raw).unwrap()["command"], "/give steam_1 Money 25");
    }
    for raw in [
        "tp steam_1 FTPoint23",
        "tp steam_1 Hill of Beginnings",
        "tp steam_1 \"Hill of Beginnings\"",
    ] {
        assert_eq!(line(raw).unwrap()["command"], "/tp steam_1 240 -512");
    }
    assert_eq!(
        line("send msg steam_1 \"quoted text\"").unwrap()["command"],
        "/send msg steam_1 \"quoted text\""
    );
    assert_eq!(catalog()["player_xp"][2], 200);
}
