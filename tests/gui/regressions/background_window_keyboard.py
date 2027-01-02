"""A window that opens in another Workspace leaves the keyboard where the person types."""
BACKEND = 'system-session'


def test_background_window_takes_no_keys(desktop, report):
    desktop.login()
    desktop.background_window_journey(report)
    desktop.logout()
