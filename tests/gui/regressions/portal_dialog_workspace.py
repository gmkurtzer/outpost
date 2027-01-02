"""A camera question opens in the Workspace of the program that asked, also when another one is in front."""
BACKEND = 'system-session'


def test_camera_question_stays_with_its_program(desktop, report):
    desktop.login()
    desktop.camera_question_journey(report)
    desktop.logout()
