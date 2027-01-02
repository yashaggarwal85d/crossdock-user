"""Asks the dashboard of a deployed app."""
import base64, json, time, urllib.error, urllib.request

ADMIN = "rustuseradmin"


class Api:
    """The dashboard's server at an address."""

    def __init__(self, address):
        self.address = address

    def awake(self, seconds):
        self.until(lambda: self.ask("/health", who=None)[0] == 200, seconds, f"no dashboard at {self.address}")

    def ask(self, path, body=None, method=None, who=ADMIN, password=None):
        headers = {"content-type": "application/json"}
        if who:
            headers["authorization"] = "Basic " + base64.b64encode(f"{who}:{password or who}".encode()).decode()
        data = None if body is None else (body if isinstance(body, bytes) else json.dumps(body).encode())
        request = urllib.request.Request(f"{self.address}/hub{path}", data, headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=240) as answer:
                status, text = answer.status, answer.read().decode()
        except urllib.error.HTTPError as e:
            status, text = e.code, e.read().decode()
        except OSError as e:
            return 0, str(e)
        try:
            return status, json.loads(text)
        except ValueError:
            return status, text

    def get(self, path, body=None, method=None):
        status, answer = self.ask(path, body, method)
        assert status == 200, f"{path}: {status} {str(answer)[:300]}"
        return answer

    @staticmethod
    def until(is_so, seconds, problem):
        end = time.time() + seconds
        while not (found := is_so()):
            assert time.time() < end, problem() if callable(problem) else problem
            time.sleep(0.3)
        return found

    def ended(self, name, seconds=120):
        """How the run ended, when all of its processes have."""
        found = lambda: [r for r in self.get("/history/completed?range_secs=3600")["runs"] if r["run_name"] == name]
        self.until(lambda: found() and not self.nodes(name), seconds, f"{name} did not end")
        return found()

    def nodes(self, name):
        return [n["node_id"] for n in self.get("/nodes")["nodes"] if n["run_name"] == name]
