from kira.chat.schedule_command import parse_schedule


def test_schedule_parser_accepts_only_bounded_commands():
    assert parse_schedule("/schedule 30 check my disk") == (30, "check my disk")
    assert parse_schedule("/زمان‌بندی 5 یادآوری") == (5, "یادآوری")
    for bad in ("schedule 5 x", "/schedule x y", "/schedule 99999999 x", "/schedule 5", ""):
        assert parse_schedule(bad) is None
