import os, sys, unittest
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import run


class Ui:
    def __init__(self, err=None):
        self.err = err

    def state(self):
        if self.err:
            raise Exception(self.err)
        return {}


class Sess:
    def __init__(self, err=None):
        self._ui = Ui(err)

    def ui(self):
        return self._ui


class ClientRefused(unittest.TestCase):
    def test_signature_refusal_is_named(self):
        self.assertIn("older than the image", run.client_refused(Sess("iyakki: the request's signature is not valid")))

    def test_other_errors_and_success_pass(self):
        self.assertEqual(run.client_refused(Sess("timed out")), "")
        self.assertEqual(run.client_refused(Sess()), "")


if __name__ == "__main__":
    unittest.main()
