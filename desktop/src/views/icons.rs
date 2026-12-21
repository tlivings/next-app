use rune::{Color, El, Icon, icon};

pub(super) fn glyph(symbol: &'static Icon, color: Color) -> El {
    icon(symbol, 18.).color(color)
}

macro_rules! symbol {
    ($name:ident, $path:literal) => {
        pub(super) static $name: Icon = Icon {
            name: stringify!($name),
            view: 24.,
            body: concat!(r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" d=""#, $path, r#""/>"#),
        };
    }
}
symbol!(
    ASSIGN,
    "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21a8 7 0 0 1 16 0"
);
symbol!(RENAME, "M4 16L16 4a2.83 2.83 0 0 1 4 4L8 20l-5 1zM14 6l4 4");
symbol!(
    SETTINGS,
    "M3 7h3m5 0h10M3 17h10m5 0h3M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0"
);
symbol!(
    SYNC,
    "M3 11a9 9 0 0 1 16-4l2 2m0-5v5h-5M21 13a9 9 0 0 1-16 4l-2-2m0 5v-5h5"
);
symbol!(SYNC_WAIT, "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l4 2");
symbol!(
    SYNC_ERROR,
    "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v6m0 3v.2"
);
symbol!(CLOCK, "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 6v6l4 2");
symbol!(PLUS, "M12 4v16M4 12h16");
symbol!(TASK_SUBJECT, "M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0");
symbol!(
    ACTIVITY,
    "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M5 12h4l2-5 3 10 2-5h3"
);
symbol!(RIGHT, "M9 6l6 6-6 6");
symbol!(DOWN, "M6 9l6 6 6-6");
symbol!(GRID, "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z");
symbol!(SELECT, "M8 9l4-4 4 4M8 15l4 4 4-4");
symbol!(
    FOLDER,
    "M2 7V6a2 2 0 0 1 2-2h5l2 2h9a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2zM2 9h20"
);
symbol!(
    COMPLETE,
    "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M8 12l3 3 5-6"
);
symbol!(RESTORE, "M4 10l5-5M4 10l5 5M4 10h10a6 6 0 0 1 0 12");
symbol!(DROPPED, "M3 4h18v5H3zM5 9v11h14V9M10 13h4");
symbol!(ALL, "M9 6h12M9 12h12M9 18h12M3 6h1M3 12h1M3 18h1");
symbol!(
    OPEN_TASK,
    "M13 4h7v7M20 4L10 14M9 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-3"
);
symbol!(NEXT, "M12 20V4m-7 7 7-7 7 7");
symbol!(
    NOTES,
    "M6 3h12a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2M8 8h8M8 12h8M8 16h5"
);
symbol!(
    COMPASS,
    "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M16 8l-2.5 5.5L8 16l2.5-5.5Z"
);
symbol!(
    INSPECTOR,
    "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2M15 4v16"
);
symbol!(
    SIDEBAR,
    "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2M9 4v16M5 8h1M5 11h1M5 14h1"
);
symbol!(CROSS, "M5 5l14 14M19 5L5 19");
symbol!(TRASH, "M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7M14 10v7");
symbol!(
    BELL,
    "M5 10a7 7 0 0 1 14 0c0 5 2 5 2 7H3c0-2 2-2 2-7M10 20a2.3 2.3 0 0 0 4 0M12 2v1"
);
symbol!(LATER, "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l3 2");
symbol!(
    SHUFFLE,
    "M3 6h2c6 0 7 12 13 12h3m-4-4 4 4-4 4M3 18h2c2 0 3-1 5-3m4-6c2-2 3-3 5-3m-4-4 4 4-4 4"
);
