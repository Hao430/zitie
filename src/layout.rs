use crate::config::{Content, Mode};

/// 一个格子要画的内容。
#[derive(Debug, Clone, Copy)]
pub enum Cell {
    /// 汉字，trace=true 表示用描红色，false 表示实心字。
    Char { ch: char, trace: bool },
    /// 空白格（临写用）。
    Blank,
}

/// 一个字对应的整组格子（若干范字/描红 + 若干空格）。
pub struct Group {
    pub cells: Vec<Cell>,
}

/// 常见中文/英文标点，默认跳过（字帖通常不练标点）。
fn is_punctuation(ch: char) -> bool {
    if ch.is_ascii_punctuation() {
        return true;
    }
    // 全角 ASCII 标点（，、（）等）映射回 ASCII 判定。
    let code = ch as u32;
    if (0xFF01..=0xFF5E).contains(&code) {
        return char::from_u32(code - 0xFEE0).is_some_and(|c| c.is_ascii_punctuation());
    }
    matches!(
        ch,
        '。' | '、'
            | '〃'
            | '〈'
            | '〉'
            | '《'
            | '》'
            | '「'
            | '」'
            | '『'
            | '』'
            | '【'
            | '】'
            | '〔'
            | '〕'
            | '〖'
            | '〗'
            | '〘'
            | '〙'
            | '〚'
            | '〛'
            | '〜'
            | '〝'
            | '〞'
            | '〟'
            | '〰'
            | '‘'
            | '’'
            | '“'
            | '”'
            | '…'
            | '‥'
            | '—'
            | '–'
            | '―'
            | '·'
            | '•'
            | '※'
            | '｡'
            | '｢'
            | '｣'
            | '､'
            | '･'
            | '｟'
            | '｠'
    )
}

/// 不占格子的字符：空白与常见零宽格式字符（如 ZWSP、BOM）。
fn is_invisible(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '\u{200B}' | '\u{FEFF}')
}

/// 统计有效字数与被跳过的标点数（与排版过滤规则一致）。
pub fn char_counts(content: &Content) -> (usize, usize) {
    let mut chars = 0;
    let mut punctuation = 0;
    for ch in content.text.chars() {
        if is_invisible(ch) {
            continue;
        }
        if content.skip_punctuation && is_punctuation(ch) {
            punctuation += 1;
        } else {
            chars += 1;
        }
    }
    (chars, punctuation)
}

/// 判断某个字在组内第 k 格是否为描红。
fn is_trace(mode: Mode, k: u32) -> bool {
    match mode {
        Mode::Solid => false,
        Mode::Trace => true,
        Mode::Fanhong => k > 0,
    }
}

/// 把文本展开成"字组"：每字 repeat 格 + blanks 个空格。
pub fn build_groups(content: &Content) -> Vec<Group> {
    let repeat = content.repeat.max(1);
    let mut groups = Vec::new();
    for ch in content.text.chars() {
        if is_invisible(ch) {
            continue;
        }
        if content.skip_punctuation && is_punctuation(ch) {
            continue;
        }
        let mut cells = Vec::with_capacity((repeat + content.blanks) as usize);
        for k in 0..repeat {
            cells.push(Cell::Char {
                ch,
                trace: is_trace(content.mode, k),
            });
        }
        for _ in 0..content.blanks {
            cells.push(Cell::Blank);
        }
        groups.push(Group { cells });
    }
    groups
}

/// 把字组按"整组不拆行"的原则装进若干行，每行最多 cols 格。
/// 组比一行还宽时退化为允许拆分。
pub fn pack_rows(groups: &[Group], cols: usize) -> Vec<Vec<Cell>> {
    let cols = cols.max(1);
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut cur: Vec<Cell> = Vec::new();

    for g in groups {
        let n = g.cells.len();
        if n == 0 {
            continue;
        }
        if n <= cols {
            if !cur.is_empty() && cur.len() + n > cols {
                rows.push(std::mem::take(&mut cur));
            }
            cur.extend_from_slice(&g.cells);
            if cur.len() == cols {
                rows.push(std::mem::take(&mut cur));
            }
        } else {
            if !cur.is_empty() {
                rows.push(std::mem::take(&mut cur));
            }
            for &c in &g.cells {
                cur.push(c);
                if cur.len() == cols {
                    rows.push(std::mem::take(&mut cur));
                }
            }
        }
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    if rows.is_empty() {
        rows.push(Vec::new());
    }
    rows
}

/// 总页数。
pub fn page_count(total_rows: usize, rows_per_page: usize) -> usize {
    total_rows.div_ceil(rows_per_page.max(1)).max(1)
}

/// 线本样式：按原文换行，每行排 cols 个格，长行自动折行；
/// 每行范字后插入 `blank_lines` 个空行用于仿写。
/// 行内字为 `Mode::Trace` 时描红，其余模式为实心范字。
pub fn build_line_rows(content: &Content, cols: usize) -> Vec<Vec<Cell>> {
    let cols = cols.max(1);
    let trace = content.mode == Mode::Trace;
    let mut rows: Vec<Vec<Cell>> = Vec::new();

    for line in content.text.split('\n') {
        let chars: Vec<char> = line
            .chars()
            .filter(|c| !is_invisible(*c))
            .filter(|c| !(content.skip_punctuation && is_punctuation(*c)))
            .collect();
        if chars.is_empty() {
            continue;
        }
        for chunk in chars.chunks(cols) {
            let row: Vec<Cell> = chunk.iter().map(|&ch| Cell::Char { ch, trace }).collect();
            rows.push(row);
            for _ in 0..content.blank_lines {
                rows.push(Vec::new());
            }
        }
    }

    if rows.is_empty() {
        rows.push(Vec::new());
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Content;

    fn content(text: &str, repeat: u32, blanks: u32) -> Content {
        Content {
            text: text.to_string(),
            repeat,
            blanks,
            ..Content::default()
        }
    }

    fn row_chars(row: &[Cell]) -> String {
        row.iter()
            .map(|c| match c {
                Cell::Char { ch, .. } => *ch,
                Cell::Blank => '_',
            })
            .collect()
    }

    #[test]
    fn build_groups_skips_whitespace_and_punctuation() {
        let groups = build_groups(&content("床 前，明月", 1, 0));
        let chars: Vec<char> = groups
            .iter()
            .map(|g| match g.cells[0] {
                Cell::Char { ch, .. } => ch,
                Cell::Blank => panic!("首格应为汉字"),
            })
            .collect();
        assert_eq!(chars, vec!['床', '前', '明', '月']);
    }

    #[test]
    fn build_groups_ignores_newlines_in_grid_mode() {
        let groups = build_groups(&content("床前\n明月", 1, 0));
        assert_eq!(groups.len(), 4);
    }

    #[test]
    fn build_groups_appends_blank_cells() {
        let groups = build_groups(&content("床", 2, 3));
        assert_eq!(groups.len(), 1);
        assert_eq!(row_chars(&groups[0].cells), "床床___");
    }

    #[test]
    fn fanhong_marks_only_first_cell_solid() {
        let mut c = content("床", 3, 0);
        c.mode = Mode::Fanhong;
        let groups = build_groups(&c);
        let flags: Vec<bool> = groups[0]
            .cells
            .iter()
            .map(|cell| match cell {
                Cell::Char { trace, .. } => *trace,
                Cell::Blank => panic!("不应出现空格"),
            })
            .collect();
        assert_eq!(flags, vec![false, true, true]);
    }

    #[test]
    fn repeat_zero_falls_back_to_one() {
        let groups = build_groups(&content("床", 0, 0));
        assert_eq!(groups[0].cells.len(), 1);
    }

    #[test]
    fn pack_rows_splits_group_wider_than_row() {
        let groups = build_groups(&content("床", 10, 0));
        let rows = pack_rows(&groups, 4);
        assert_eq!(
            rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
            vec![4, 4, 2]
        );
    }

    #[test]
    fn pack_rows_exact_fill_pushes_row() {
        let groups = build_groups(&content("床前", 2, 1)); // 每组 3 格
        let rows = pack_rows(&groups, 3);
        assert_eq!(rows.len(), 2);
        assert_eq!(row_chars(&rows[0]), "床床_");
        assert_eq!(row_chars(&rows[1]), "前前_");
    }

    #[test]
    fn pack_rows_of_nothing_yields_one_empty_row() {
        let rows = pack_rows(&[], 10);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].is_empty());
    }

    #[test]
    fn pack_rows_never_exceeds_cols() {
        let groups = build_groups(&content("床前明月光疑是地上霜", 3, 2));
        for cols in 1..=12 {
            for row in pack_rows(&groups, cols) {
                assert!(row.len() <= cols, "cols={cols} 行宽 {} 超限", row.len());
            }
        }
    }

    #[test]
    fn page_count_rounds_up_and_has_minimum_one() {
        assert_eq!(page_count(0, 10), 1);
        assert_eq!(page_count(1, 10), 1);
        assert_eq!(page_count(10, 10), 1);
        assert_eq!(page_count(11, 10), 2);
        assert_eq!(
            page_count(5, 0),
            5,
            "rows_per_page 为 0 时按 1 行处理，不应除零"
        );
    }

    #[test]
    fn build_line_rows_splits_by_newline_and_inserts_blanks() {
        let mut c = content("床前\n明月", 3, 2);
        c.blank_lines = 1;
        let rows = build_line_rows(&c, 10);
        assert_eq!(rows.len(), 4);
        assert_eq!(row_chars(&rows[0]), "床前");
        assert!(rows[1].is_empty());
        assert_eq!(row_chars(&rows[2]), "明月");
        assert!(rows[3].is_empty());
    }

    #[test]
    fn build_line_rows_wraps_long_lines() {
        let mut c = content("床前明月", 3, 0);
        c.blank_lines = 0;
        let rows = build_line_rows(&c, 3);
        assert_eq!(rows.len(), 2);
        assert_eq!(row_chars(&rows[0]), "床前明");
        assert_eq!(row_chars(&rows[1]), "月");
    }

    #[test]
    fn build_line_rows_of_empty_text_yields_one_empty_row() {
        let c = content("  \n  ", 1, 0);
        let rows = build_line_rows(&c, 10);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].is_empty());
    }

    #[test]
    fn punctuation_can_be_kept_when_skip_disabled() {
        let mut c = content("床，前", 1, 0);
        c.skip_punctuation = false;
        let groups = build_groups(&c);
        assert_eq!(groups.len(), 3);

        c.skip_punctuation = true;
        let groups = build_groups(&c);
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn all_punctuation_or_whitespace_yields_no_groups() {
        let c = content("，。！  \n\t", 2, 1);
        assert!(build_groups(&c).is_empty());
    }

    #[test]
    fn punctuation_covers_cjk_and_fullwidth_forms() {
        // 全角字母 Ａ 不是标点，用来确认全角判定只认标点。
        let punct = "「」『』〔〕【】《》〈〉、。〃〜•※｡｢｣､．，－／";
        let c = content(punct, 1, 0);
        assert!(build_groups(&c).is_empty());
        let rows = build_line_rows(&c, 10);
        assert!(rows.iter().all(|r| r.is_empty()));
        assert_eq!(build_groups(&content("Ａ", 1, 0)).len(), 1);
    }

    #[test]
    fn char_counts_match_filtering_and_ignore_zero_width_chars() {
        let mut c = content("床\u{200B}，前\u{FEFF}", 1, 0);
        assert_eq!(char_counts(&c), (2, 1));

        c.skip_punctuation = false;
        assert_eq!(char_counts(&c), (3, 0));
        assert_eq!(build_groups(&c).len(), 3);
        assert_eq!(row_chars(&build_line_rows(&c, 10)[0]), "床，前");
    }

    #[test]
    fn solid_and_trace_modes_ignore_position() {
        let mut c = content("床", 2, 0);
        c.mode = Mode::Solid;
        let solid = build_groups(&c);
        assert!(solid[0]
            .cells
            .iter()
            .all(|cell| matches!(cell, Cell::Char { trace: false, .. })));

        c.mode = Mode::Trace;
        let trace = build_groups(&c);
        assert!(trace[0]
            .cells
            .iter()
            .all(|cell| matches!(cell, Cell::Char { trace: true, .. })));
    }

    #[test]
    fn pack_rows_handles_group_wider_than_row_with_non_empty_prefix() {
        // 单字组先占 3 格，再放一个 6 格的超宽组：先把当前行推出，再按 cols=4 拆开
        let narrow = Group {
            cells: vec![
                Cell::Char {
                    ch: '床',
                    trace: false
                };
                3
            ],
        };
        let wide = Group {
            cells: vec![
                Cell::Char {
                    ch: '永',
                    trace: false
                };
                6
            ],
        };
        let rows = pack_rows(&[narrow, wide], 4);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].len(), 3);
        assert_eq!(rows[1].len(), 4);
        assert_eq!(rows[2].len(), 2);
    }

    #[test]
    fn build_line_rows_supports_trace_mode_and_zero_blank_lines() {
        let mut c = content("床，前\n明", 1, 0);
        c.mode = Mode::Trace;
        c.blank_lines = 0;
        c.skip_punctuation = true;
        let rows = build_line_rows(&c, 10);
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .flatten()
            .all(|cell| matches!(cell, Cell::Char { trace: true, .. })));

        // cols=0 时按 1 列处理，不应 panic
        let rows = build_line_rows(&c, 0);
        assert!(rows.len() >= 3);
    }

    #[test]
    fn pack_rows_handles_zero_cols_as_one_column() {
        let groups = build_groups(&content("床前", 1, 0));
        let rows = pack_rows(&groups, 0);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.len() == 1));
    }
}
