use egui::{Context, Rect, pos2, vec2};
use rw_bridge::NullRuntime;
use rw_core::AppState;
use rw_vim::{Mode, Scope, VimState};

use super::buffer::{Buffer, Position};
use super::motions::{self, Motion};
use super::parser::KeyInput;
use super::*;
use crate::definitions::Definitions;
use crate::layout::Layout;
use crate::model::Workspace;

fn editor(xml: &str) -> Editor {
    let mut editor = Editor::new(None);
    editor.workspace = Workspace::parse(xml).unwrap();
    editor.layout = Layout::default();
    editor.definitions = Definitions::default();
    editor.workspace_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
    editor
}

fn vim() -> VimState {
    VimState {
        enabled: true,
        scope: Scope::Workspace,
        mode: Mode::Normal,
        ..VimState::default()
    }
}

fn press(editor: &mut Editor, vim: &mut VimState, keys: &str) {
    let app = AppState::default();
    let mut rt = NullRuntime::default();
    let mut state = std::mem::take(&mut editor.vim);
    state.ensure_cursor(editor);
    for ch in keys.chars() {
        let input = if ch.is_ascii_uppercase() {
            KeyInput::upper(ch)
        } else {
            KeyInput::ch(ch)
        };
        let recording = state.macros.is_recording();
        let stop = ch == 'q';
        if recording && !stop {
            state.macros.record(input);
        }
        state.handle_input(editor, vim, &app, &mut rt, input);
    }
    editor.vim = state;
}

fn press_ctrl(editor: &mut Editor, vim: &mut VimState, ch: char) {
    let app = AppState::default();
    let mut rt = NullRuntime::default();
    let mut state = std::mem::take(&mut editor.vim);
    state.ensure_cursor(editor);
    let input = KeyInput {
        ch: Some(ch),
        ctrl: true,
        shift: false,
        enter: false,
    };
    state.handle_input(editor, vim, &app, &mut rt, input);
    editor.vim = state;
}

fn buffer(editor: &Editor) -> Buffer {
    Buffer::build(&editor.workspace, &editor.layout, &editor.definitions)
}

const STACK: &str = r#"<xml>
    <block type="event_whenflagclicked" id="a">
        <next><block type="motion_movesteps" id="b">
            <value name="STEPS"><shadow type="math_number" id="n"><field name="NUM">10</field></shadow></value>
            <next><block type="motion_turnright" id="c"/></next>
        </block></next>
    </block>
</xml>"#;

#[test]
fn buffer_preorder_includes_followers_and_inputs() {
    let editor = editor(STACK);
    let buffer = buffer(&editor);
    let ids: Vec<&str> = buffer
        .blocks
        .iter()
        .map(|block| block.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b", "c"]);
    assert_eq!(buffer.roots, vec![0]);
    assert_eq!(buffer.stacks[0], vec![0, 1, 2]);
    assert_eq!(buffer.get("b").unwrap().args.len(), 2); // block + STEPS slot
    assert!(buffer.get("b").unwrap().search.contains("10"));
}

#[test]
fn motions_walk_preorder_spines_and_stacks() {
    let editor = editor(
        &STACK.replace(
            "</xml>",
            r#"<block type="looks_say" id="d" x="0" y="200">
                <value name="MESSAGE"><shadow type="text" id="m"><field name="TEXT">hi</field></shadow></value>
            </block></xml>"#,
        ),
    );
    let buffer = buffer(&editor);
    let view = editor.view(editor.workspace_rect);
    let viewport = editor.workspace_rect;
    let nav = |from: &str, motion: Motion| {
        let pos = Position::Block(from.to_owned());
        motions::navigate(&buffer, &pos, &motion, 1, view, viewport).map(|pos| pos.block().clone())
    };
    assert_eq!(nav("b", Motion::Next).as_deref(), Some("c"));
    assert_eq!(nav("b", Motion::Prev).as_deref(), Some("a"));
    assert_eq!(nav("c", Motion::LineStart).as_deref(), Some("a"));
    assert_eq!(nav("b", Motion::LineEnd).as_deref(), Some("c"));
    assert_eq!(nav("a", Motion::NextStack).as_deref(), Some("d"));
    assert_eq!(nav("d", Motion::PrevStack).as_deref(), Some("a"));
    assert_eq!(nav("c", Motion::Last).as_deref(), Some("d"));
    assert_eq!(
        nav("a", Motion::Viewport(motions::Viewport::Middle)).map(|id| id != "a"),
        Some(true)
    );
}

#[test]
fn arg_motion_cycles_block_fields_and_slots() {
    let editor = editor(
        r#"<xml><block type="motion_movesteps" id="b">
            <value name="STEPS"><shadow type="math_number" id="n"><field name="NUM">10</field></shadow></value>
        </block></xml>"#,
    );
    let buffer = buffer(&editor);
    let view = editor.view(editor.workspace_rect);
    let viewport = editor.workspace_rect;
    let start = Position::Block("b".into());
    let slot = motions::navigate(&buffer, &start, &Motion::ArgNext, 1, view, viewport).unwrap();
    assert_eq!(
        slot,
        Position::Input {
            block: "b".into(),
            name: "STEPS".into()
        }
    );
    let back = motions::navigate(&buffer, &slot, &Motion::ArgPrev, 1, view, viewport).unwrap();
    assert_eq!(back, start);
}

#[test]
fn text_objects_select_arguments_blocks_stacks_and_scripts() {
    let editor = editor(STACK);
    let buffer = buffer(&editor);
    let cursor = Position::Block("b".into());
    let ib = textobjects::select(&buffer, &cursor, 'i', 'b', 1);
    assert_eq!(ib.blocks, vec![1]);
    let ab = textobjects::select(&buffer, &cursor, 'a', 'b', 1);
    assert_eq!(ab.blocks, vec![1, 2]);
    let is = textobjects::select(&buffer, &cursor, 'i', 's', 1);
    assert_eq!(is.blocks, vec![0, 1, 2]);
    let iscript = textobjects::select(&buffer, &cursor, 'i', 'S', 1);
    assert_eq!(iscript.blocks, vec![0, 1, 2]);
}

#[test]
fn x_deletes_one_block_and_heals_the_follower() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "x");
    assert!(!editor.workspace.blocks.contains_key("b"));
    assert_eq!(editor.workspace.blocks["a"].next.as_deref(), Some("c"));
    assert_eq!(editor.workspace.blocks["c"].next, None);
    assert_eq!(editor.workspace.roots, vec!["a"]);
}

#[test]
fn count_dd_deletes_a_spine_run_and_promotes_the_follower() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "2dd");
    assert!(!editor.workspace.blocks.contains_key("a"));
    assert!(!editor.workspace.blocks.contains_key("b"));
    assert!(editor.workspace.blocks.contains_key("c"));
    assert_eq!(editor.workspace.roots, vec!["c"]);
    assert_eq!(editor.workspace.blocks["c"].at, pos2(0.0, 0.0));
}

#[test]
fn undo_restores_a_delete_as_one_step() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "x");
    assert!(!editor.workspace.blocks.contains_key("b"));
    press(&mut editor, &mut vim, "u");
    assert!(editor.workspace.blocks.contains_key("b"));
    assert_eq!(editor.workspace.blocks["a"].next.as_deref(), Some("b"));
}

#[test]
fn yank_and_paste_splice_the_copy_and_keep_the_follower() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "yy");
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    assert_eq!(editor.workspace.blocks["a"].next.as_deref(), Some("b"));
    press(&mut editor, &mut vim, "p");
    let root = &editor.workspace.blocks["a"];
    let copy = root.next.clone().expect("pasted after a");
    assert_ne!(copy, "b");
    assert_eq!(editor.workspace.blocks[&copy].next.as_deref(), Some("b"));
    assert_eq!(editor.workspace.blocks["b"].next.as_deref(), Some("c"));
    assert_eq!(editor.workspace.blocks.len(), 6); // a, b, c, n, copy, copy's shadow
}

#[test]
fn paste_uses_the_named_register() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("c".into())));
    press(&mut editor, &mut vim, "\"ayy");
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "\"ap");
    let copy = editor.workspace.blocks["a"].next.clone().unwrap();
    assert_ne!(copy, "c");
    assert!(editor.workspace.blocks.contains_key(&copy));
}

#[test]
fn insert_after_splices_a_register() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    let source =
        Workspace::parse(r#"<xml><block type="motion_turnleft" id="tpl"/></xml>"#).unwrap();
    editor.flyout.workspace = source.clone();
    let register = insert::register_from(&source, "tpl", &editor).unwrap();
    let head = insert::place(
        &mut editor,
        &register,
        &insert::Placement::After(Position::Block("a".into())),
    )
    .unwrap();
    assert_eq!(
        editor.workspace.blocks["a"].next.as_deref(),
        Some(head.as_str())
    );
    assert_eq!(editor.workspace.blocks[&head].next.as_deref(), Some("b"));
    let _ = &mut vim;
}

#[test]
fn insert_inside_top_places_before_the_existing_branch() {
    let mut editor = editor(
        r#"<xml><block type="control_if" id="if">
            <statement name="SUBSTACK"><block type="motion_movesteps" id="old"/></statement>
        </block></xml>"#,
    );
    let source =
        Workspace::parse(r#"<xml><block type="motion_turnleft" id="tpl"/></xml>"#).unwrap();
    editor.flyout.workspace = source.clone();
    let register = insert::register_from(&source, "tpl", &editor).unwrap();
    let head = insert::place(
        &mut editor,
        &register,
        &insert::Placement::InsideTop {
            holder: "if".into(),
            name: "SUBSTACK".into(),
        },
    )
    .unwrap();
    assert_eq!(
        editor.workspace.blocks["if"].inputs["SUBSTACK"]
            .active
            .as_deref(),
        Some(head.as_str())
    );
    assert_eq!(editor.workspace.blocks[&head].next.as_deref(), Some("old"));
}

#[test]
fn search_matches_comments_and_custom_block_names() {
    let editor = editor(
        r#"<xml>
            <block type="motion_movesteps" id="a"><comment id="c">jump twice</comment></block>
            <block type="procedures_call" id="call">
                <mutation proccode="do thing %s"/>
            </block>
        </xml>"#,
    );
    let buffer = buffer(&editor);
    assert_eq!(super::search::find(&buffer, None, "jump", false), Some(0));
    assert_eq!(
        super::search::find(&buffer, None, "do thing", false),
        Some(1)
    );
}

#[test]
fn paste_count_places_multiple_copies() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "yy");
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "3p");
    // a -> copy1 -> copy2 -> copy3 -> b -> c
    let mut current = "a".to_owned();
    let mut copies = 0;
    while let Some(next) = editor.workspace.blocks[&current].next.clone() {
        if next != "b" && next != "c" {
            copies += 1;
        }
        current = next;
    }
    assert_eq!(copies, 3);
    assert_eq!(editor.workspace.blocks["b"].next.as_deref(), Some("c"));
}

#[test]
fn dot_repeats_a_delete_at_the_new_cursor() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "x");
    assert!(!editor.workspace.blocks.contains_key("b"));
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, ".");
    assert!(!editor.workspace.blocks.contains_key("a"));
    assert!(editor.workspace.roots.iter().any(|id| id == "c"));
}

#[test]
fn dot_repeats_a_paste_with_the_same_register() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("c".into())));
    press(&mut editor, &mut vim, "yy");
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "p");
    let first = editor.workspace.blocks["a"].next.clone().unwrap();
    press(&mut editor, &mut vim, ".");
    let second = editor.workspace.blocks[&first].next.clone().unwrap();
    assert_ne!(first, second);
    assert_eq!(editor.workspace.blocks[&second].next.as_deref(), Some("b"));
}

#[test]
fn marks_and_macros_round_trip() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("c".into())));
    press(&mut editor, &mut vim, "ma");
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "'a");
    assert_eq!(editor.vim.cursor, Some(Position::Block("c".into())));

    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "qaxq");
    assert!(!editor.workspace.blocks.contains_key("b"));
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "@a");
    assert!(!editor.workspace.blocks.contains_key("a"));
}

#[test]
fn change_cancel_deletes_then_undo_restores_one_step() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    let mut rt = NullRuntime::default();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "cc");
    assert!(!editor.workspace.blocks.contains_key("a"));
    let mut state = std::mem::take(&mut editor.vim);
    state.cancel_picker(&mut editor, &mut rt);
    editor.vim = state;
    press(&mut editor, &mut vim, "u");
    assert!(editor.workspace.blocks.contains_key("a"));
    assert_eq!(editor.workspace.blocks["a"].next.as_deref(), Some("b"));
}

#[test]
fn literal_value_creation_uses_the_input_check() {
    let mut editor = editor(
        r#"<xml><block type="motion_movesteps" id="b">
            <value name="STEPS"></value>
        </block></xml>"#,
    );
    let buffer = buffer(&editor);
    let cursor = Position::Input {
        block: "b".into(),
        name: "STEPS".into(),
    };
    let (literal, field) = insert::value_at(&mut editor, &buffer, &cursor, false).unwrap();
    assert!(editor.workspace.blocks.contains_key(&literal));
    assert_eq!(
        editor.workspace.blocks["b"].inputs["STEPS"]
            .active
            .as_deref(),
        Some(literal.as_str())
    );
    assert!(!field.is_empty());
}

#[test]
fn value_edit_reuses_an_existing_shadow() {
    let mut editor = editor(
        r#"<xml><block type="motion_movesteps" id="b">
            <value name="STEPS"><shadow type="math_number" id="n"><field name="NUM">10</field></shadow></value>
        </block></xml>"#,
    );
    let buffer = buffer(&editor);
    let count = editor.workspace.blocks.len();
    let cursor = Position::Input {
        block: "b".into(),
        name: "STEPS".into(),
    };
    let (block, field) = insert::value_at(&mut editor, &buffer, &cursor, false).unwrap();
    assert_eq!(block, "n");
    assert_eq!(field, "NUM");
    assert_eq!(editor.workspace.blocks.len(), count);
}

#[test]
fn menu_fields_apply_the_scratch_value() {
    let mut editor = editor(
        r#"<xml><block type="looks_switchcostumeto" id="b">
            <field name="COSTUME">costume1</field>
        </block></xml>"#,
    );
    assert!(insert::apply_menu(
        &mut editor,
        "b",
        "COSTUME",
        "costume2",
        "costume2"
    ));
    assert_eq!(
        editor.workspace.blocks["b"].fields["COSTUME"].text,
        "costume2"
    );
}

#[test]
fn vim_input_consumes_keys_from_the_shared_state() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    let ctx = Context::default();
    let app = AppState::default();
    let mut rt = NullRuntime::default();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    vim.keys.push(rw_vim::VimKey::from_key(
        egui::Key::X,
        egui::Modifiers::NONE,
        false,
    ));
    let mut consumed = false;
    let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
        consumed = editor.vim_input(ctx, &mut vim, &app, &mut rt);
    });
    output.textures_delta.clear();
    assert!(consumed);
    assert!(!editor.workspace.blocks.contains_key("b"));
    let mut idle = true;
    let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
        idle = editor.vim_input(ctx, &mut vim, &app, &mut rt);
    });
    output.textures_delta.clear();
    assert!(!idle);
}

#[test]
fn consecutive_vim_input_frames_keep_the_cursor_moving() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    let app = AppState::default();
    let mut rt = NullRuntime::default();
    let ctx = Context::default();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    for expected in ["b", "c"] {
        vim.keys.push(rw_vim::VimKey::from_key(
            egui::Key::J,
            egui::Modifiers::NONE,
            false,
        ));
        let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
            editor.vim_input(ctx, &mut vim, &app, &mut rt);
        });
        output.textures_delta.clear();
        assert_eq!(editor.vim.cursor, Some(Position::Block(expected.into())));
    }
}

#[test]
fn c_commit_is_one_undo_transaction_with_the_inserted_block() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    let mut rt = NullRuntime::default();
    editor.flyout.workspace =
        Workspace::parse(r#"<xml><block type="motion_turnleft" id="tpl"/></xml>"#).unwrap();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    let original_count = editor.workspace.blocks.len();
    press(&mut editor, &mut vim, "cc");
    let mut state = std::mem::take(&mut editor.vim);
    let picker = state.picker.take().unwrap();
    let choice = insert::PickerChoice {
        label: "turn left".into(),
        opcode: "motion_turnleft".into(),
        category: "motion".into(),
        root: "tpl".into(),
        search: "motion turnleft turn left".into(),
    };
    let app = AppState::default();
    state.commit_picker(&mut editor, &mut vim, &app, &mut rt, picker, choice);
    editor.vim = state;
    assert!(!editor.workspace.blocks.contains_key("a"));
    assert_eq!(editor.workspace.blocks.len(), original_count);
    press(&mut editor, &mut vim, "u");
    assert!(editor.workspace.blocks.contains_key("a"));
    assert_eq!(editor.workspace.blocks.len(), original_count);
}

#[test]
fn paste_before_keeps_the_cursor_chain() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "yy");
    editor.vim.set_cursor(Some(Position::Block("c".into())));
    press(&mut editor, &mut vim, "P");
    let copy = editor.workspace.blocks["b"].next.clone().unwrap();
    assert_ne!(copy, "c");
    assert_eq!(editor.workspace.blocks[&copy].next.as_deref(), Some("c"));
    assert_eq!(editor.workspace.blocks["a"].next.as_deref(), Some("b"));
}

#[test]
fn delete_to_end_removes_the_spine_tail() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "D");
    assert!(editor.workspace.blocks.contains_key("a"));
    assert!(!editor.workspace.blocks.contains_key("b"));
    assert!(!editor.workspace.blocks.contains_key("c"));
    assert_eq!(editor.workspace.blocks["a"].next, None);
}

#[test]
fn deleting_a_branch_block_clears_the_statement_input() {
    let mut editor = editor(
        r#"<xml><block type="control_if" id="if">
            <statement name="SUBSTACK"><block type="motion_movesteps" id="then"/></statement>
        </block></xml>"#,
    );
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("then".into())));
    press(&mut editor, &mut vim, "x");
    assert!(editor.workspace.blocks.contains_key("if"));
    assert!(!editor.workspace.blocks.contains_key("then"));
    assert!(
        editor.workspace.blocks["if"].inputs["SUBSTACK"]
            .active
            .is_none()
    );
}

#[test]
fn tab_payload_does_not_move_the_cursor() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "gt");
    assert_eq!(vim.command_payload.as_deref(), Some("gt"));
    assert_eq!(editor.vim.cursor, Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "gT");
    assert_eq!(vim.command_payload.as_deref(), Some("gT"));
    assert_eq!(editor.vim.cursor, Some(Position::Block("b".into())));
    // The existing g bindings are untouched.
    press(&mut editor, &mut vim, "gg");
    assert_eq!(editor.vim.cursor, Some(Position::Block("a".into())));
}

#[test]
fn gd_jumps_to_the_custom_block_definition() {
    let mut editor = editor(
        r#"<xml>
            <block type="procedures_definition" id="def">
                <value name="custom_block"><shadow type="procedures_prototype" id="proto">
                    <mutation proccode="do thing %s"/>
                </shadow></value>
            </block>
            <block type="procedures_call" id="call">
                <mutation proccode="do thing %s"/>
            </block>
        </xml>"#,
    );
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("call".into())));
    press(&mut editor, &mut vim, "gd");
    assert_eq!(editor.vim.cursor, Some(Position::Block("def".into())));
}

#[test]
fn find_repeats_with_semicolon_and_comma() {
    let mut editor = editor(
        r#"<xml>
            <block type="motion_movesteps" id="a"/>
            <block type="looks_say" id="b" x="0" y="100">
                <value name="MESSAGE"><shadow type="text" id="tb"><field name="TEXT">xylophone</field></shadow></value>
            </block>
            <block type="looks_say" id="c" x="0" y="200">
                <value name="MESSAGE"><shadow type="text" id="tc"><field name="TEXT">x</field></shadow></value>
            </block>
        </xml>"#,
    );
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "fx");
    assert_eq!(editor.vim.cursor, Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, ";");
    assert_eq!(editor.vim.cursor, Some(Position::Block("c".into())));
    press(&mut editor, &mut vim, ",");
    assert_eq!(editor.vim.cursor, Some(Position::Block("b".into())));
}

#[test]
fn dot_repeats_a_visual_delete_by_block_count() {
    let mut editor = editor(&STACK.replace(
        "</xml>",
        r#"<block type="looks_say" id="d" x="0" y="200"/></xml>"#,
    ));
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "v2jd");
    assert!(!editor.workspace.blocks.contains_key("a"));
    assert!(!editor.workspace.blocks.contains_key("b"));
    assert!(!editor.workspace.blocks.contains_key("c"));
    assert!(editor.workspace.blocks.contains_key("d"));
    editor.vim.set_cursor(Some(Position::Block("d".into())));
    press(&mut editor, &mut vim, ".");
    assert!(!editor.workspace.blocks.contains_key("d"));
}

#[test]
fn picker_choices_do_not_require_the_middle_click_addon() {
    let mut editor = editor(STACK);
    editor.flyout.workspace =
        Workspace::parse(r#"<xml><block type="motion_turnleft" id="tpl"/></xml>"#).unwrap();
    let choices = insert::choices(&editor);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].root, "tpl");
    assert!(choices[0].search.contains("turnleft"));
}

#[test]
fn vim_focus_registers_blocks_and_fields() {
    let mut editor = editor(
        r#"<xml><block type="looks_say" id="say">
            <value name="MESSAGE"><shadow type="text" id="t"><field name="TEXT">hi</field></shadow></value>
        </block></xml>"#,
    );
    let ctx = Context::default();
    let theme = rw_theme::Theme::default();
    theme.install(&ctx);
    let ws = editor.workspace.clone();
    let definitions = Definitions::default();
    let mut built = None;
    ctx.run_ui(egui::RawInput::default(), |ui| {
        let palette = crate::definitions::Palette::new(&theme, false, false);
        built = Some(Layout::build(
            ui.ctx(),
            &ws,
            &definitions,
            palette,
            None,
            |_, _| Vec::new(),
        ));
    })
    .drop_without_applying_deltas();
    editor.layout = built.unwrap();
    let mut vim = vim();
    ctx.run_ui(egui::RawInput::default(), |ui| {
        editor.vim_focus(ui.ctx(), &mut vim);
    })
    .drop_without_applying_deltas();
    assert!(
        vim.focus
            .nodes()
            .iter()
            .any(|node| matches!(node.kind, rw_vim::FocusKind::Block))
    );
    assert!(
        vim.focus
            .nodes()
            .iter()
            .any(|node| matches!(node.kind, rw_vim::FocusKind::Field))
    );
}

#[test]
fn vim_help_lists_the_block_bindings() {
    assert!(
        Editor::vim_help()
            .iter()
            .any(|(keys, _)| keys.contains("dd"))
    );
    assert!(
        Editor::vim_help()
            .iter()
            .any(|(keys, _)| keys.contains("iw"))
    );
}

#[test]
fn visual_line_yank_pastes_multiple_runs() {
    let mut editor = editor(
        r#"<xml>
            <block type="motion_movesteps" id="a"><next><block type="motion_turnright" id="b"/></next></block>
            <block type="looks_say" id="d" x="0" y="200"/>
        </xml>"#,
    );
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "V2jy");
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "p");
    // The first pasted run is a..b, then the second run (d), then the original b.
    let mut chain = Vec::new();
    let mut current = "a".to_owned();
    while let Some(next) = editor.workspace.blocks[&current].next.clone() {
        chain.push(next.clone());
        current = next;
    }
    assert_eq!(chain.len(), 4);
    assert_eq!(
        editor.workspace.blocks[&chain[0]].opcode,
        "motion_movesteps"
    );
    assert_eq!(
        editor.workspace.blocks[&chain[1]].opcode,
        "motion_turnright"
    );
    assert_eq!(editor.workspace.blocks[&chain[2]].opcode, "looks_say");
    assert_eq!(chain[3], "b");
}

#[test]
fn dot_repeats_change_with_the_picker_template() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    let mut rt = NullRuntime::default();
    editor.flyout.workspace =
        Workspace::parse(r#"<xml><block type="motion_turnleft" id="tpl"/></xml>"#).unwrap();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    let original_count = editor.workspace.blocks.len();
    press(&mut editor, &mut vim, "cc");
    let mut state = std::mem::take(&mut editor.vim);
    let picker = state.picker.take().unwrap();
    let choice = insert::PickerChoice {
        label: "turn left".into(),
        opcode: "motion_turnleft".into(),
        category: "motion".into(),
        root: "tpl".into(),
        search: "motion turnleft turn left".into(),
    };
    let app = AppState::default();
    state.commit_picker(&mut editor, &mut vim, &app, &mut rt, picker, choice);
    editor.vim = state;
    assert!(!editor.workspace.blocks.contains_key("a"));
    press(&mut editor, &mut vim, ".");
    assert_eq!(editor.workspace.blocks.len(), original_count);
    assert!(editor.workspace.blocks.contains_key("b"));
}

#[test]
fn visual_line_selects_whole_stacks() {
    let mut editor = editor(&STACK.replace(
        "</xml>",
        r#"<block type="looks_say" id="d" x="0" y="200"/></xml>"#,
    ));
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    press(&mut editor, &mut vim, "V");
    assert_eq!(vim.mode, Mode::VisualLine);
    press(&mut editor, &mut vim, "d");
    assert!(!editor.workspace.blocks.contains_key("a"));
    assert!(editor.workspace.blocks.contains_key("d"));
}

fn command(editor: &mut Editor, vim: &mut VimState, line: &str) -> bool {
    let ctx = Context::default();
    let app = AppState::default();
    let mut rt = NullRuntime::default();
    editor.vim_command(&ctx, vim, &app, &mut rt, line)
}

#[test]
fn ex_ranges_delete_and_yank() {
    let mut ed = editor(STACK);
    let mut vs = vim();
    ed.vim.set_cursor(Some(Position::Block("a".into())));
    assert!(command(&mut ed, &mut vs, "1,2d"));
    assert!(!ed.workspace.blocks.contains_key("a"));
    assert!(!ed.workspace.blocks.contains_key("b"));
    assert!(ed.workspace.blocks.contains_key("c"));
    assert_eq!(ed.workspace.roots, vec!["c"]);

    let mut ed = editor(STACK);
    let mut vs = vim();
    ed.vim.set_cursor(Some(Position::Block("a".into())));
    ed.vim.last_visual = Some((
        Position::Block("a".into()),
        Position::Block("b".into()),
        false,
    ));
    assert!(command(&mut ed, &mut vs, "'<,'>y"));
    assert!(ed.vim.registers.get(None).is_some());
}

#[test]
fn ex_percent_delete_and_undo_are_one_transaction() {
    let mut ed = editor(STACK);
    let mut vs = vim();
    ed.vim.set_cursor(Some(Position::Block("b".into())));
    assert!(command(&mut ed, &mut vs, "%d"));
    assert!(ed.workspace.blocks.is_empty());
    press(&mut ed, &mut vs, "u");
    assert!(ed.workspace.blocks.contains_key("a"));
    assert!(ed.workspace.blocks.contains_key("b"));
    assert!(ed.workspace.blocks.contains_key("c"));
}

#[test]
fn ex_normal_replays_keys_with_one_undo() {
    let mut ed = editor(STACK);
    let mut vs = vim();
    ed.vim.set_cursor(Some(Position::Block("a".into())));
    assert!(command(&mut ed, &mut vs, "normal 2x"));
    assert!(!ed.workspace.blocks.contains_key("a"));
    assert!(!ed.workspace.blocks.contains_key("b"));
    press(&mut ed, &mut vs, "u");
    assert!(ed.workspace.blocks.contains_key("a"));
    assert!(ed.workspace.blocks.contains_key("b"));
    assert!(ed.workspace.blocks.contains_key("c"));
}

#[test]
fn ex_substitute_updates_fields_and_dot_repeats() {
    let mut ed = editor(
        r#"<xml><block type="looks_say" id="say">
            <value name="MESSAGE"><shadow type="text" id="t"><field name="TEXT">foo foo</field></shadow></value>
        </block></xml>"#,
    );
    let mut vs = vim();
    ed.vim.set_cursor(Some(Position::Block("say".into())));
    assert!(command(&mut ed, &mut vs, "s/foo/bar/g"));
    assert_eq!(ed.workspace.blocks["t"].fields["TEXT"].text, "bar bar");
    assert!(matches!(ed.vim.last_change, Some(Change::Substitute(_))));
    // The dot replay applies to the current block.
    press(&mut ed, &mut vs, ".");
    assert_eq!(ed.workspace.blocks["t"].fields["TEXT"].text, "bar bar");
}

#[test]
fn ex_make_rename_and_global_delete() {
    let mut ed = editor(STACK);
    let mut vs = vim();
    assert!(command(&mut ed, &mut vs, "mk var score -l"));
    assert!(
        ed.workspace
            .variables
            .values()
            .any(|variable| variable.name == "score" && variable.local)
    );
    assert!(command(&mut ed, &mut vs, "rename var score points"));
    assert!(
        ed.workspace
            .variables
            .values()
            .any(|variable| variable.name == "points")
    );
    press(&mut ed, &mut vs, "u");
    assert!(
        ed.workspace
            .variables
            .values()
            .any(|variable| variable.name == "score")
    );

    let mut ed = editor(
        r#"<xml>
            <block type="looks_say" id="say"><value name="MESSAGE"><shadow type="text" id="t"><field name="TEXT">needle</field></shadow></value></block>
            <block type="motion_movesteps" id="move"/>
        </xml>"#,
    );
    let mut vs = vim();
    assert!(command(&mut ed, &mut vs, "g/needle/d"));
    assert!(!ed.workspace.blocks.contains_key("say"));
    assert!(ed.workspace.blocks.contains_key("move"));
}

#[test]
fn ex_returns_false_for_app_commands() {
    let mut ed = editor(STACK);
    let mut vs = vim();
    assert!(!command(&mut ed, &mut vs, "set novim"));
    assert!(!command(&mut ed, &mut vs, "theme dark"));
}

#[test]
fn search_submission_uses_the_shared_command_kind() {
    let mut ed = editor(
        r#"<xml>
            <block type="motion_movesteps" id="a"/>
            <block type="looks_say" id="b" x="0" y="100">
                <value name="MESSAGE"><shadow type="text" id="t"><field name="TEXT">hello</field></shadow></value>
            </block>
        </xml>"#,
    );
    let mut vs = vim();
    ed.vim.set_cursor(Some(Position::Block("a".into())));
    vs.last_command_kind = Some(rw_vim::CommandKind::Search);
    vs.search_backwards = false;
    assert!(command(&mut ed, &mut vs, "hello"));
    assert_eq!(ed.vim.cursor, Some(Position::Block("b".into())));
}

#[test]
fn gv_reselects_and_ctrl_v_enters_visual_block() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.last_visual = Some((
        Position::Block("a".into()),
        Position::Block("b".into()),
        false,
    ));
    editor.vim.set_cursor(Some(Position::Block("c".into())));
    press(&mut editor, &mut vim, "gv");
    assert_eq!(vim.mode, Mode::Visual);
    assert_eq!(editor.vim.visual_anchor, Some(Position::Block("a".into())));
    assert_eq!(editor.vim.cursor, Some(Position::Block("b".into())));

    // The helper has no escape key path; leave visual directly.
    vim.mode = Mode::Normal;
    editor.vim.visual_anchor = None;
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press_ctrl(&mut editor, &mut vim, 'v');
    assert_eq!(vim.mode, Mode::VisualBlock);
}

#[test]
fn s_jumps_to_the_next_matching_label_character() {
    let mut editor = editor(
        &STACK.replace(
            "</xml>",
            r#"<block type="looks_say" id="d" x="0" y="200">
                <value name="MESSAGE"><shadow type="text" id="t"><field name="TEXT">xylophone</field></shadow></value>
            </block></xml>"#,
        ),
    );
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "sx");
    assert_eq!(editor.vim.cursor, Some(Position::Block("d".into())));
}

#[test]
fn g_semicolon_uses_the_change_list() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.changes.push(Position::Block("c".into()));
    editor.vim.change_index = editor.vim.changes.len();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    press(&mut editor, &mut vim, "g;");
    assert_eq!(editor.vim.cursor, Some(Position::Block("c".into())));
}

#[test]
fn ex_dollar_ranges_resolve_to_the_last_block() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    assert!(command(&mut editor, &mut vim, ":$d"));
    assert!(editor.workspace.blocks.contains_key("a"));
    assert!(editor.workspace.blocks.contains_key("b"));
    assert!(!editor.workspace.blocks.contains_key("c"));
}

#[test]
fn ex_dot_dollar_range_starts_at_the_current_block() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("b".into())));
    assert!(command(&mut editor, &mut vim, ".,$d"));
    assert!(editor.workspace.blocks.contains_key("a"));
    assert!(!editor.workspace.blocks.contains_key("b"));
    assert!(!editor.workspace.blocks.contains_key("c"));
}

#[test]
fn ex_substitute_dot_repeats_on_the_current_block() {
    let mut editor = editor(
        r#"<xml>
            <block type="looks_say" id="one"><value name="MESSAGE"><shadow type="text" id="t1"><field name="TEXT">foo</field></shadow></value></block>
            <block type="looks_say" id="two" x="0" y="100"><value name="MESSAGE"><shadow type="text" id="t2"><field name="TEXT">foo</field></shadow></value></block>
        </xml>"#,
    );
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("one".into())));
    assert!(command(&mut editor, &mut vim, "s/foo/bar/"));
    assert_eq!(editor.workspace.blocks["t1"].fields["TEXT"].text, "bar");
    editor.vim.set_cursor(Some(Position::Block("two".into())));
    press(&mut editor, &mut vim, ".");
    assert_eq!(editor.workspace.blocks["t2"].fields["TEXT"].text, "bar");
}

#[test]
fn slash_opens_the_shared_search_command_line() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    let ctx = Context::default();
    let app = AppState::default();
    let mut rt = NullRuntime::default();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    vim.keys.push(rw_vim::VimKey::from_key(
        egui::Key::Slash,
        egui::Modifiers::NONE,
        false,
    ));
    let mut output = ctx.run_pass(egui::RawInput::default(), |ctx| {
        editor.vim_input(ctx, &mut vim, &app, &mut rt);
    });
    output.textures_delta.clear();
    assert_eq!(vim.mode, Mode::Search);
    assert_eq!(
        vim.command.as_ref().map(|command| command.kind),
        Some(rw_vim::CommandKind::Search)
    );
}

#[test]
fn ex_put_uses_the_yank_register() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("c".into())));
    assert!(command(&mut editor, &mut vim, "y"));
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    assert!(command(&mut editor, &mut vim, "put"));
    let copy = editor.workspace.blocks["a"].next.clone().unwrap();
    assert_ne!(copy, "b");
    assert_eq!(editor.workspace.blocks[&copy].next.as_deref(), Some("b"));
}

#[test]
fn ex_format_and_define_are_block_commands() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    assert!(command(&mut editor, &mut vim, "format"));
    assert!(command(&mut editor, &mut vim, "define"));
    assert!(matches!(
        editor.dialog,
        Some(crate::widgets::Dialog::Procedure(_))
    ));
}

#[test]
fn ex_make_list_and_substitute_range() {
    let mut editor = editor(
        r#"<xml>
            <block type="looks_say" id="one"><value name="MESSAGE"><shadow type="text" id="t1"><field name="TEXT">cat</field></shadow></value></block>
            <block type="looks_say" id="two" x="0" y="100"><value name="MESSAGE"><shadow type="text" id="t2"><field name="TEXT">cat</field></shadow></value></block>
        </xml>"#,
    );
    let mut vim = vim();
    assert!(command(&mut editor, &mut vim, "mk list names"));
    assert!(
        editor
            .workspace
            .variables
            .values()
            .any(|variable| variable.name == "names" && variable.kind == "list")
    );
    editor.vim.set_cursor(Some(Position::Block("one".into())));
    editor.vim.last_visual = Some((
        Position::Block("one".into()),
        Position::Block("two".into()),
        false,
    ));
    assert!(command(&mut editor, &mut vim, "'<,'>s/cat/dog/"));
    assert_eq!(editor.workspace.blocks["t1"].fields["TEXT"].text, "dog");
    assert_eq!(editor.workspace.blocks["t2"].fields["TEXT"].text, "dog");
}

#[test]
fn dot_repeats_the_change_recorded_by_normal() {
    let mut editor = editor(STACK);
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Block("a".into())));
    assert!(command(&mut editor, &mut vim, "normal x"));
    assert!(!editor.workspace.blocks.contains_key("a"));
    editor.vim.set_cursor(Some(Position::Block("c".into())));
    press(&mut editor, &mut vim, ".");
    assert!(!editor.workspace.blocks.contains_key("c"));
}

#[test]
fn system_register_copies_a_text_field() {
    let mut editor = editor(
        r#"<xml><block type="looks_switchcostumeto" id="b"><field name="COSTUME">costume1</field></block></xml>"#,
    );
    let mut vim = vim();
    editor.vim.set_cursor(Some(Position::Field {
        block: "b".into(),
        name: "COSTUME".into(),
    }));
    press(&mut editor, &mut vim, "\"+yy");
    assert_eq!(editor.pending_clipboard_text.as_deref(), Some("costume1"));
    assert_eq!(editor.vim.text_clipboard.as_deref(), Some("costume1"));
    editor.vim.text_clipboard = Some("costume2".into());
    press(&mut editor, &mut vim, "\"+p");
    assert_eq!(
        editor.workspace.blocks["b"].fields["COSTUME"].text,
        "costume2"
    );
}
