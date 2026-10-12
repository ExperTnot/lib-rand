VIDEO_EXTS = {
    ".mp4", ".m4v", ".mkv", ".avi", ".webm", ".mov", ".wmv", ".flv",
    ".mpg", ".mpeg", ".mpe", ".ts", ".m2ts", ".mts", ".vob", ".3gp",
    ".ogv", ".divx", ".asf", ".rm", ".rmvb", ".f4v", ".mxf",
}

AUDIO_EXTS = {
    ".mp3", ".flac", ".wav", ".ogg", ".oga", ".opus", ".m4a", ".aac",
    ".wma", ".aiff", ".aif", ".ape", ".wv", ".mpc", ".tta", ".ac3",
    ".dts", ".amr", ".au", ".ra",
}

GRID_PRESETS = [
    (1, 1),
    (1, 2),
    (2, 2),
    (2, 3),
    (3, 3),
    (3, 4),
    (4, 4),
    (4, 5),
    (5, 6),
    (6, 8),
]

THUMB_QUALITY = [("Small", 256), ("Medium", 384), ("Large", 512), ("Extra large", 768)]

RESCAN_INTERVALS = [
    ("Off", 0),
    ("Every minute", 60),
    ("Every 5 minutes", 300),
    ("Every 15 minutes", 900),
    ("Every hour", 3600),
]

MAX_HISTORY_BATCHES = 500

DEFAULTS = {
    "paths": [],
    "ignore_case": True,
    "filter_audio": True,
    "filter_video": True,
    "grid_rows": 2,
    "grid_cols": 3,
    "layout_memory": "sticky",
    "karma_mode": "pool",
    "half_life_hours": 6.0,
    "pool_window_value": 20,
    "pool_window_unit": "percent",
    "theme": "system",
    "thumb_width": 512,
    "card_details": "hover",
    "rescan_on_start": True,
    "rescan_interval_sec": 0,
    "native_video_thumbs": True,
    "ffmpeg_path": "",
    "ffprobe_path": "",
    "custom_players": [],
    "default_player": "",
}
