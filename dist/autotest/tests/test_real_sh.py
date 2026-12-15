"""The read-only rule of `expect-sh` on a real machine (dist/devtest/devui.py shell_refusal)."""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "devtest"))
import devui  # noqa: E402


class ShellRefusal(unittest.TestCase):
    def test_listing_and_reading_commands_are_allowed(self):
        for ok in ["cat /etc/iyakki-release", "uname -sr", "ls /proc/asound", "head -1 /proc/asound/card1/pcm0p/sub0/status", "df -h /",
                   "ps | grep -c iyakki", "grep -c RUNNING /proc/asound/card1/pcm0p/sub0/status && echo ok", "echo done", "test -f /etc/iyakki-release"]:
            self.assertIsNone(devui.shell_refusal(ok), ok)

    def test_the_sound_device_loop_of_the_radio_check_is_allowed(self):
        cmd = "for f in /proc/asound/card*/pcm*p/sub*/status; do head -1 $f; done"
        self.assertIsNone(devui.shell_refusal(cmd))

    def test_a_command_that_changes_something_is_refused(self):
        for bad in ["rm -rf /tmp/x", "dd if=/dev/zero of=/tmp/x", "kill 1", "reboot", "chmod 777 /etc", "mv a b", "cp a b", "sh -c id", "wget http://x", "sed -i s/a/b/ f"]:
            self.assertIsNotNone(devui.shell_refusal(bad), bad)

    def test_redirection_substitution_and_background_jobs_are_refused(self):
        for bad in ["echo x > /tmp/f", "echo x >> /tmp/f", "cat `id`", "echo $(id)", "cat /etc/passwd &", "cat <(id)"]:
            self.assertIsNotNone(devui.shell_refusal(bad), bad)

    def test_a_refused_command_hidden_after_a_separator_is_found(self):
        for bad in ["cat /etc/hostname; rm -rf /tmp/x", "echo a && reboot", "cat a | sh", "echo a || kill 1", "echo a\nrm b"]:
            self.assertIsNotNone(devui.shell_refusal(bad), bad)

    def test_an_empty_command_is_refused(self):
        self.assertEqual(devui.shell_refusal("   "), "an empty command")

    def test_a_plain_assignment_is_allowed_and_a_keyword_alone_does_not_hide_a_command(self):
        self.assertIsNone(devui.shell_refusal("x=1; echo $x"))
        self.assertIsNotNone(devui.shell_refusal("if true; then rm a; fi"))

    def test_expect_sh_on_a_real_machine_refuses_before_running_anything(self):
        d = devui.Device("nobody-home", client="/bin/false", kind="real")
        with self.assertRaises(devui.CheckFailed):
            d.sh("rm -rf /")


if __name__ == "__main__":
    unittest.main()
