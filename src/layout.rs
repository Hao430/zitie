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

