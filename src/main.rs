use std::collections::VecDeque;
use std::io;
use std::io::IsTerminal;
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyModifiers};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::ExecutableCommand;
use futures_util::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, Borders, Gauge, List, ListItem, Paragraph, Sparkline, Tabs, Wrap,
};
use ratatui::Terminal;

#[derive(Debug, Parser)]
#[command(name = "ratatui-demo", version, about = "Async Ratatui TUI demo")]
struct Args {
    /// Tick rate in milliseconds.
    #[arg(long, default_value_t = 500)]
    tick_rate_ms: u64,

    /// Color theme.
    #[arg(long, value_enum, default_value_t = Theme::Ocean)]
    theme: Theme,

    /// Title to show in the header.
    #[arg(long, default_value = "Postbox Control Room")]
    title: String,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Theme {
    Ocean,
    Desert,
}

#[derive(Debug)]
struct App {
    title: String,
    start: Instant,
    should_quit: bool,
    selected: usize,
    items: Vec<String>,
    logs: VecDeque<String>,
    progress: f64,
    spark: Vec<u64>,
    tab: usize,
    tick_count: u64,
    theme: Theme,
}

impl App {
    fn new(title: String, theme: Theme) -> Self {
        let items = vec![
            "edge-proxy".to_string(),
            "crdt-sync".to_string(),
            "propagators".to_string(),
            "autodiff".to_string(),
            "algebra-core".to_string(),
        ];
        let mut logs = VecDeque::with_capacity(200);
        logs.push_back("boot: system initialized".to_string());
        logs.push_back("net: peers=3, latency=12ms".to_string());
        logs.push_back("jobs: queue warmed".to_string());
        Self {
            title,
            start: Instant::now(),
            should_quit: false,
            selected: 0,
            items,
            logs,
            progress: 0.13,
            spark: vec![2, 3, 3, 4, 6, 8, 13, 21, 18, 15, 12, 10],
            tab: 0,
            tick_count: 0,
            theme,
        }
    }

    fn on_tick(&mut self) {
        self.tick_count = self.tick_count.wrapping_add(1);
        self.progress = (self.progress + 0.0075) % 1.0;
        if self.tick_count % 2 == 0 {
            let next = 8 + (self.tick_count % 13) as u64 + (self.selected as u64 * 2);
            self.spark.push(next);
            if self.spark.len() > 32 {
                self.spark.remove(0);
            }
        }
        if self.tick_count % 10 == 0 {
            let msg = format!(
                "tick {}: {} ok",
                self.tick_count,
                self.items[self.selected]
            );
            self.push_log(msg);
        }
    }

    fn on_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Up => {
                if self.selected > 0 {
                    self.selected -= 1;
                }
            }
            KeyCode::Down => {
                if self.selected + 1 < self.items.len() {
                    self.selected += 1;
                }
            }
            KeyCode::Left => {
                if self.tab > 0 {
                    self.tab -= 1;
                }
            }
            KeyCode::Right => {
                if self.tab < 2 {
                    self.tab += 1;
                }
            }
            KeyCode::Tab => {
                if self.tab < 2 {
                    self.tab += 1;
                }
            }
            KeyCode::BackTab => {
                if self.tab > 0 {
                    self.tab -= 1;
                }
            }
            KeyCode::Char('l') => {
                self.push_log("manual: operator event".to_string());
            }
            KeyCode::Char('r') => {
                self.progress = 0.0;
                self.push_log("reset: progress gauge".to_string());
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.should_quit = true;
            }
            _ => {}
        }
    }

    fn push_log(&mut self, line: String) {
        if self.logs.len() >= 200 {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    fn colors(&self) -> ThemeColors {
        match self.theme {
            Theme::Ocean => ThemeColors {
                accent: Color::Cyan,
                accent_alt: Color::Blue,
                fg: Color::White,
                bg: Color::Black,
                muted: Color::Gray,
            },
            Theme::Desert => ThemeColors {
                accent: Color::Yellow,
                accent_alt: Color::LightRed,
                fg: Color::White,
                bg: Color::Black,
                muted: Color::DarkGray,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ThemeColors {
    accent: Color,
    accent_alt: Color,
    fg: Color,
    bg: Color,
    muted: Color,
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let args = Args::parse();
    if !io::stdout().is_terminal() {
        eprintln!("ratatui-demo requires a real TTY (run in a terminal).");
        return Ok(());
    }
    let mut terminal = setup_terminal()?;
    let result = run_app(&mut terminal, args).await;
    restore_terminal(&mut terminal)?;
    result
}

async fn run_app(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, args: Args) -> io::Result<()> {
    let mut app = App::new(args.title, args.theme);
    let mut tick = tokio::time::interval(Duration::from_millis(args.tick_rate_ms));
    let mut events = EventStream::new();

    loop {
        terminal.draw(|frame| ui(frame, &app))?;

        tokio::select! {
            _ = tick.tick() => {
                app.on_tick();
            }
            maybe_event = events.next() => {
                if let Some(Ok(Event::Key(key))) = maybe_event {
                    app.on_key(key);
                }
            }
        }

        if app.should_quit {
            break;
        }
    }

    Ok(())
}

fn setup_terminal() -> io::Result<Terminal<CrosstermBackend<io::Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    stdout.execute(EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;
    Ok(terminal)
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> io::Result<()> {
    disable_raw_mode()?;
    terminal.backend_mut().execute(LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    Ok(())
}

fn ui(frame: &mut ratatui::Frame<'_>, app: &App) {
    let colors = app.colors();
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(3),
        ])
        .split(frame.size());

    render_header(frame, root[0], app, colors);
    render_body(frame, root[1], app, colors);
    render_footer(frame, root[2], colors);
}

fn render_header(frame: &mut ratatui::Frame<'_>, area: Rect, app: &App, colors: ThemeColors) {
    let uptime = Instant::now().duration_since(app.start);
    let subtitle = format!(
        "uptime {:02}:{:02}:{:02}  |  tick {}",
        uptime.as_secs() / 3600,
        (uptime.as_secs() % 3600) / 60,
        uptime.as_secs() % 60,
        app.tick_count
    );

    let header = Paragraph::new(Text::from(vec![
        Line::from(Span::styled(
            app.title.as_str(),
            Style::default().fg(colors.accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            subtitle,
            Style::default().fg(colors.muted),
        )),
    ]))
    .block(Block::default().borders(Borders::BOTTOM));

    frame.render_widget(header, area);
}

fn render_body(frame: &mut ratatui::Frame<'_>, area: Rect, app: &App, colors: ThemeColors) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(35), Constraint::Percentage(65)])
        .split(area);

    render_service_list(frame, chunks[0], app, colors);
    render_dashboard(frame, chunks[1], app, colors);
}

fn render_service_list(frame: &mut ratatui::Frame<'_>, area: Rect, app: &App, colors: ThemeColors) {
    let items: Vec<ListItem> = app
        .items
        .iter()
        .enumerate()
        .map(|(idx, name)| {
            let style = if idx == app.selected {
                Style::default().fg(colors.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(colors.fg)
            };
            ListItem::new(Line::from(Span::styled(name.as_str(), style)))
        })
        .collect();

    let block = Block::default()
        .title("services")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(colors.muted));

    let list = List::new(items).block(block);
    frame.render_widget(list, area);
}

fn render_dashboard(frame: &mut ratatui::Frame<'_>, area: Rect, app: &App, colors: ThemeColors) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(5),
            Constraint::Length(7),
            Constraint::Min(5),
        ])
        .split(area);

    render_tabs(frame, chunks[0], app, colors);
    render_gauge(frame, chunks[1], app, colors);
    render_sparkline(frame, chunks[2], app, colors);
    render_logs(frame, chunks[3], app, colors);
}

fn render_tabs(frame: &mut ratatui::Frame<'_>, area: Rect, app: &App, colors: ThemeColors) {
    let titles: Vec<Line> = ["deploy", "traffic", "lattice"]
        .iter()
        .map(|t| Line::from(Span::raw(*t)))
        .collect();
    let tabs = Tabs::new(titles)
        .select(app.tab)
        .block(Block::default().borders(Borders::ALL).title("view"))
        .style(Style::default().fg(colors.fg))
        .highlight_style(Style::default().fg(colors.accent).add_modifier(Modifier::BOLD));
    frame.render_widget(tabs, area);
}

fn render_gauge(frame: &mut ratatui::Frame<'_>, area: Rect, app: &App, colors: ThemeColors) {
    let label = format!("sync {:.0}%", app.progress * 100.0);
    let gauge = Gauge::default()
        .block(Block::default().title("replication").borders(Borders::ALL))
        .gauge_style(Style::default().fg(colors.accent_alt))
        .label(label)
        .ratio(app.progress);
    frame.render_widget(gauge, area);
}

fn render_sparkline(frame: &mut ratatui::Frame<'_>, area: Rect, app: &App, colors: ThemeColors) {
    let spark = Sparkline::default()
        .block(Block::default().title("latency").borders(Borders::ALL))
        .data(&app.spark)
        .style(Style::default().fg(colors.accent));
    frame.render_widget(spark, area);
}

fn render_logs(frame: &mut ratatui::Frame<'_>, area: Rect, app: &App, colors: ThemeColors) {
    let lines: Vec<Line> = app
        .logs
        .iter()
        .rev()
        .take(area.height.saturating_sub(2) as usize)
        .rev()
        .map(|line| Line::from(Span::raw(line.as_str())))
        .collect();

    let log = Paragraph::new(lines)
        .block(Block::default().title("events").borders(Borders::ALL))
        .style(Style::default().fg(colors.fg))
        .wrap(Wrap { trim: true });

    frame.render_widget(log, area);
}

fn render_footer(frame: &mut ratatui::Frame<'_>, area: Rect, colors: ThemeColors) {
    let help = "q/esc quit  |  up/down select  |  left/right tab  |  l log  |  r reset";
    let footer = Paragraph::new(help)
        .style(Style::default().fg(colors.muted))
        .block(Block::default().borders(Borders::TOP));
    frame.render_widget(footer, area);
}
