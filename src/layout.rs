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
    matches!(
        ch,
        '，' | '。' | '、' | '；' | '：' | '？' | '！' | '“' | '”' | '‘' | '’'
            | '（' | '）' | '《' | '》' | '〈' | '〉' | '【' | '】' | '…' | '—' | '·'
            | '～' | ',' | '.' | ';' | ':' | '?' | '!' | '"' | '\'' | '(' | ')' | '['
            | ']' | '{' | '}' | '<' | '>' | '/' | '\\' | '|' | '-' | '_' | '~'
    )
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
        if ch.is_whitespace() {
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
            .filter(|c| !c.is_whitespace())
            .filter(|c| !(content.skip_punctuation && is_punctuation(*c)))
            .collect();
        if chars.is_empty() {
            continue;
        }
        for chunk in chars.chunks(cols) {
            let row: Vec<Cell> = chunk
                .iter()
                .map(|&ch| Cell::Char { ch, trace })
                .collect();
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
        assert_eq!(rows.iter().map(|r| r.len()).collect::<Vec<_>>(), vec![4, 4, 2]);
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
        assert_eq!(page_count(5, 0), 5, "rows_per_page 为 0 时按 1 行处理，不应除零");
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
}

