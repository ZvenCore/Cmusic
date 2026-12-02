use crate::app::App;
use crate::core::types::{SourceTab, ViewMode};
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;

pub fn handle_event(app: &mut App, evt: Event) {
    match evt {
        Event::Key(key) if key.kind == KeyEventKind::Press => handle_key(app, key),
        Event::Mouse(mouse) => handle_mouse(app, mouse),
        Event::Paste(text) => insert_pasted_text(app, &text),
        _ => {}
    }
}

fn insert_pasted_text(app: &mut App, text: &str) {
    let clean = text.trim().trim_matches('"');
    if app.show_folder_picker {
        app.folder_input.push_str(clean);
    } else if app.search_focused {
        app.search_query.push_str(clean);
        if matches!(app.active_tab, SourceTab::Local | SourceTab::MostPlayed) {
            app.rebuild_current_tab_view();
        }
    }
}

fn paste_from_clipboard(app: &mut App) {
    let mut clipboard = match arboard::Clipboard::new() {
        Ok(clipboard) => clipboard,
        Err(e) => {
            app.set_status(format!("Буфер обмена недоступен: {e}"));
            return;
        }
    };
    match clipboard.get_text() {
        Ok(text) => insert_pasted_text(app, &text),
        Err(_) => app.set_status("В буфере обмена нет текста"),
    }
}

fn handle_key(app: &mut App, key: KeyEvent) {
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(
            normalize_key_code(key.code),
            KeyCode::Char('v') | KeyCode::Char('V')
        )
    {
        paste_from_clipboard(app);
        return;
    }

    if key.modifiers.contains(KeyModifiers::CONTROL)
        && normalize_key_code(key.code) == KeyCode::Char('c')
    {
        app.should_quit = true;
        return;
    }

    if app.show_folder_picker {
        match key.code {
            KeyCode::Esc => {
                app.show_folder_picker = false;
            }
            KeyCode::Up => {
                app.folder_preset_idx = app.folder_preset_idx.saturating_sub(1);
                if let Some((_, p)) = app.folder_presets.get(app.folder_preset_idx) {
                    app.folder_input = p.display().to_string();
                }
            }
            KeyCode::Down => {
                if !app.folder_presets.is_empty() {
                    app.folder_preset_idx =
                        (app.folder_preset_idx + 1).min(app.folder_presets.len() - 1);
                    if let Some((_, p)) = app.folder_presets.get(app.folder_preset_idx) {
                        app.folder_input = p.display().to_string();
                    }
                }
            }
            KeyCode::Backspace => {
                app.folder_input.pop();
            }
            KeyCode::Enter => {
                let raw = app
                    .folder_input
                    .trim()
                    .trim_matches(|c| c == '"' || c == '\'');
                let target = if !raw.is_empty() {
                    crate::config::expand_user_path(raw)
                } else if let Some((_, p)) = app.folder_presets.get(app.folder_preset_idx) {
                    p.clone()
                } else {
                    return;
                };
                app.set_library_folder(target);
            }
            KeyCode::Char(c) => {
                app.folder_input.push(c);
            }
            _ => {}
        }
        return;
    }

    // Commands use physical keys and therefore work in the Russian layout too.
    // Text input above (folder picker and search) deliberately keeps the original characters.
    let command_code = normalize_key_code(key.code);

    if app.show_settings {
        match command_code {
            KeyCode::Esc | KeyCode::Char('o') | KeyCode::Char('O') | KeyCode::Char('q') => {
                app.show_settings = false;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !app.audio_devices.is_empty() {
                    app.settings_selected =
                        (app.settings_selected + 1).min(app.audio_devices.len() - 1);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.settings_selected = app.settings_selected.saturating_sub(1);
            }
            KeyCode::Enter => {
                app.apply_selected_device();
            }
            KeyCode::Char('c') | KeyCode::Char('C') => {
                app.open_folder_picker();
            }
            KeyCode::Char('m') | KeyCode::Char('M') => {
                app.toggle_output_mode();
            }
            KeyCode::Char('i') | KeyCode::Char('I') => {
                app.install_yt_dlp();
            }
            _ => {}
        }
        return;
    }

    if app.show_help {
        if matches!(
            command_code,
            KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Char('Q')
        ) {
            app.show_help = false;
        }
        return;
    }

    if app.search_focused {
        match key.code {
            KeyCode::Esc => {
                app.search_focused = false;
            }
            KeyCode::Enter => {
                app.submit_search();
            }
            KeyCode::Backspace => {
                app.search_query.pop();
                if matches!(app.active_tab, SourceTab::Local | SourceTab::MostPlayed) {
                    app.rebuild_current_tab_view();
                }
            }
            KeyCode::Char(c) => {
                app.search_query.push(c);
                if matches!(app.active_tab, SourceTab::Local | SourceTab::MostPlayed) {
                    app.rebuild_current_tab_view();
                }
            }
            _ => {}
        }
        return;
    }

    match command_code {
        KeyCode::Char('q') | KeyCode::Char('Q') => app.should_quit = true,
        KeyCode::Char('?') => app.show_help = !app.show_help,
        KeyCode::Char('o') | KeyCode::Char('O') => app.open_settings(),
        KeyCode::Char('/') => app.search_focused = true,
        KeyCode::Esc => {
            if app.view_mode == ViewMode::Zen {
                app.view_mode = ViewMode::Split;
            } else if !app.search_query.is_empty() {
                app.search_query.clear();
                if matches!(app.active_tab, SourceTab::Local | SourceTab::MostPlayed) {
                    app.rebuild_current_tab_view();
                }
            }
        }
        KeyCode::Tab | KeyCode::Char('f') | KeyCode::Char('F') => app.toggle_zen(),
        KeyCode::Char('l') | KeyCode::Char('L') => {
            if app.view_mode == ViewMode::Zen {
                app.cycle_zen_layout();
            } else {
                app.view_mode = ViewMode::Zen;
            }
        }
        KeyCode::Char(' ') => app.toggle_pause(),
        KeyCode::Enter => {
            if app.view_mode == ViewMode::Split {
                app.play_current_tab_selection();
            }
        }
        KeyCode::Backspace => {
            if app.view_mode == ViewMode::Split && app.active_tab == SourceTab::Local {
                app.exit_playlist();
            }
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if app.view_mode == ViewMode::Zen {
                app.scroll_lyrics(1);
            } else {
                app.move_active_list(1);
            }
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if app.view_mode == ViewMode::Zen {
                app.scroll_lyrics(-1);
            } else {
                app.move_active_list(-1);
            }
        }
        KeyCode::PageDown => app.move_active_list(15),
        KeyCode::PageUp => app.move_active_list(-15),
        KeyCode::Home => match app.active_tab {
            SourceTab::Local | SourceTab::MostPlayed => app.selected_idx = 0,
            SourceTab::YouTube => app.yt_selected = 0,
            SourceTab::Radio => app.radio_selected = 0,
        },
        KeyCode::End => match app.active_tab {
            SourceTab::Local | SourceTab::MostPlayed if !app.local_rows.is_empty() => {
                app.selected_idx = app.local_rows.len() - 1;
            }
            SourceTab::YouTube if !app.yt_items.is_empty() => {
                app.yt_selected = app.yt_items.len() - 1;
            }
            SourceTab::Radio if !app.radio_stations.is_empty() => {
                app.radio_selected = app.radio_stations.len() - 1;
            }
            _ => {}
        },
        KeyCode::Right => {
            if key.modifiers.contains(KeyModifiers::SHIFT) {
                app.next_track();
            } else {
                app.seek_relative_ms(10_000);
            }
        }
        KeyCode::Left => {
            if key.modifiers.contains(KeyModifiers::SHIFT) {
                app.prev_track();
            } else {
                app.seek_relative_ms(-10_000);
            }
        }
        KeyCode::Char('n') | KeyCode::Char('N') => app.next_track(),
        KeyCode::Char('p') | KeyCode::Char('P') => app.prev_track(),
        KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Char(']') => app.adjust_volume(0.05),
        KeyCode::Char('-') | KeyCode::Char('[') => app.adjust_volume(-0.05),
        KeyCode::Char('x') | KeyCode::Char('X') => app.play_random(),
        KeyCode::Char('z') | KeyCode::Char('Z') => app.toggle_shuffle(),
        KeyCode::Char('r') | KeyCode::Char('R') => app.cycle_repeat(),
        KeyCode::Char('v') | KeyCode::Char('V') => app.cycle_cover_mode(),
        KeyCode::Char('g') | KeyCode::Char('G') => app.cycle_glyph_palette(),
        KeyCode::Char('e') | KeyCode::Char('E') => app.cycle_visualizer_mode(),
        KeyCode::Char('d') | KeyCode::Char('D') => app.download_selected_yt(),
        KeyCode::Char('i') | KeyCode::Char('I') => {
            if app.active_tab == SourceTab::YouTube && !app.yt_dlp_available {
                app.install_yt_dlp();
            }
        }
        KeyCode::Char('b') | KeyCode::Char('B') => app.toggle_favorite_radio(),
        KeyCode::Char('s') => {
            if app.active_tab == SourceTab::Local {
                app.cycle_sort(false);
            }
        }
        KeyCode::Char('S') => {
            if app.active_tab == SourceTab::Local {
                app.cycle_sort(true);
            }
        }
        KeyCode::Char('1') => app.switch_tab(SourceTab::Local),
        KeyCode::Char('2') => app.switch_tab(SourceTab::YouTube),
        KeyCode::Char('3') => app.switch_tab(SourceTab::Radio),
        KeyCode::Char('4') => app.switch_tab(SourceTab::MostPlayed),
        _ => {}
    }
}

/// Maps Russian letters to the Latin letters on the same physical keyboard keys.
fn normalize_key_code(code: KeyCode) -> KeyCode {
    match code {
        KeyCode::Char(c) => KeyCode::Char(map_russian_layout_char(c)),
        other => other,
    }
}

fn map_russian_layout_char(c: char) -> char {
    let lower = c.to_lowercase().next().unwrap_or(c);
    let mapped = match lower {
        'й' => 'q',
        'ц' => 'w',
        'у' => 'e',
        'к' => 'r',
        'е' => 't',
        'н' => 'y',
        'г' => 'u',
        'ш' => 'i',
        'щ' => 'o',
        'з' => 'p',
        'х' => '[',
        'ъ' => ']',
        'ф' => 'a',
        'ы' => 's',
        'в' => 'd',
        'а' => 'f',
        'п' => 'g',
        'р' => 'h',
        'о' => 'j',
        'л' => 'k',
        'д' => 'l',
        'ж' => ';',
        'э' => '\'',
        'я' => 'z',
        'ч' => 'x',
        'с' => 'c',
        'м' => 'v',
        'и' => 'b',
        'т' => 'n',
        'ь' => 'm',
        'б' => ',',
        'ю' => '.',
        _ => return c,
    };
    if c.is_uppercase() {
        mapped.to_ascii_uppercase()
    } else {
        mapped
    }
}

fn in_rect(x: u16, y: u16, r: Rect) -> bool {
    x >= r.x && x < r.x.saturating_add(r.width) && y >= r.y && y < r.y.saturating_add(r.height)
}

fn handle_mouse(app: &mut App, mouse: MouseEvent) {
    let x = mouse.column;
    let y = mouse.row;
    let hb = app.hitboxes;

    match mouse.kind {
        MouseEventKind::ScrollUp => {
            if in_rect(x, y, hb.btn_vol) {
                app.adjust_volume(0.05);
            } else if in_rect(x, y, hb.track_list) {
                app.move_active_list(-3);
            }
        }
        MouseEventKind::ScrollDown => {
            if in_rect(x, y, hb.btn_vol) {
                app.adjust_volume(-0.05);
            } else if in_rect(x, y, hb.track_list) {
                app.move_active_list(3);
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            app.search_focused = false;
            if in_rect(x, y, hb.btn_back10) {
                app.seek_relative_ms(-10_000);
            } else if in_rect(x, y, hb.btn_prev) {
                app.prev_track();
            } else if in_rect(x, y, hb.btn_play) {
                app.toggle_pause();
            } else if in_rect(x, y, hb.btn_next) {
                app.next_track();
            } else if in_rect(x, y, hb.btn_fwd10) {
                app.seek_relative_ms(10_000);
            } else if in_rect(x, y, hb.btn_shuffle) {
                app.toggle_shuffle();
            } else if in_rect(x, y, hb.btn_repeat) {
                app.cycle_repeat();
            } else if in_rect(x, y, hb.btn_zen_layout) && app.view_mode == ViewMode::Zen {
                app.cycle_zen_layout();
            } else if in_rect(x, y, hb.btn_cover_mode) {
                app.cycle_cover_mode();
            } else if in_rect(x, y, hb.btn_glyph_mode) {
                app.cycle_glyph_palette();
            } else if in_rect(x, y, hb.btn_viz_mode) {
                app.cycle_visualizer_mode();
            } else if in_rect(x, y, hb.progress_bar) {
                if let Some(dur) = app.snapshot.duration_ms
                    && hb.progress_bar.width > 0
                {
                    let rel = (x - hb.progress_bar.x) as f64 / hb.progress_bar.width as f64;
                    let target = (dur as f64 * rel.clamp(0.0, 1.0)) as u64;
                    app.seek_to_ms(target);
                }
            } else if in_rect(x, y, hb.tab_local) {
                app.switch_tab(SourceTab::Local);
            } else if in_rect(x, y, hb.tab_youtube) {
                app.switch_tab(SourceTab::YouTube);
            } else if in_rect(x, y, hb.tab_radio) {
                app.switch_tab(SourceTab::Radio);
            } else if in_rect(x, y, hb.tab_top) {
                app.switch_tab(SourceTab::MostPlayed);
            } else if in_rect(x, y, hb.search_box) {
                app.search_focused = true;
            } else if in_rect(x, y, hb.sort_btn) && app.active_tab == SourceTab::Local {
                app.cycle_sort(false);
            } else if in_rect(x, y, hb.track_list) && app.view_mode == ViewMode::Split {
                let row = (y - hb.track_list.y) as usize;
                app.click_active_list_row(row);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_layout_maps_to_physical_hotkeys() {
        assert_eq!(normalize_key_code(KeyCode::Char('й')), KeyCode::Char('q'));
        assert_eq!(normalize_key_code(KeyCode::Char('щ')), KeyCode::Char('o'));
        assert_eq!(normalize_key_code(KeyCode::Char('а')), KeyCode::Char('f'));
        assert_eq!(normalize_key_code(KeyCode::Char('т')), KeyCode::Char('n'));
        assert_eq!(normalize_key_code(KeyCode::Char('з')), KeyCode::Char('p'));
        assert_eq!(normalize_key_code(KeyCode::Char('Ы')), KeyCode::Char('S'));
        assert_eq!(normalize_key_code(KeyCode::Char('Щ')), KeyCode::Char('O'));
        assert_eq!(normalize_key_code(KeyCode::Char('с')), KeyCode::Char('c'));
    }

    #[test]
    fn normalization_keeps_ascii_and_special_keys() {
        assert_eq!(normalize_key_code(KeyCode::Char('q')), KeyCode::Char('q'));
        assert_eq!(normalize_key_code(KeyCode::Char('/')), KeyCode::Char('/'));
        assert_eq!(normalize_key_code(KeyCode::Esc), KeyCode::Esc);
        assert_eq!(normalize_key_code(KeyCode::Tab), KeyCode::Tab);
    }
}
