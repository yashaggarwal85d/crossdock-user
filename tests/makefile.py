#!/usr/bin/env python3
"""Runs the Makefile on Windows, macOS or Linux with nothing but make and what the
system brings along, and looks at what it would send to the servers.

An `ssh`, an `sftp` and a `docker` that only note what they were given take the place of the real ones. That the other side
does its part is tested by deployment.py.
"""
import io, json, os, shutil, subprocess, sys, tarfile, tempfile
from pathlib import Path

WINDOWS = os.name == "nt"
NOTES = """import json, pathlib, sys
folder = pathlib.Path(__file__).parent / "calls"
folder.mkdir(exist_ok=True)
for number in range(100):
    try:  # Two may begin at the same time.
        call = open(folder / f"{number:03}.json", "x")
        break
    except FileExistsError:
        pass
with call:
    json.dump(sys.argv[1:], call)
docker = sys.argv[1] == "docker"
pathlib.Path(call.name).with_suffix(".in").write_bytes(b"" if docker else sys.stdin.buffer.read())
if docker and "load" in sys.argv:  # As the files may have been made elsewhere.
    print("Loaded image: elsewhere.example.com:5000/app:7" + ("-builder" if "builder" in sys.argv[-1] else ""))
if docker and "save" in sys.argv:
    pathlib.Path(sys.argv[sys.argv.index("-o") + 1]).write_text("two images")
if sys.argv[1] == "sftp" and (folder.parent / "breaks").exists():  # The line does, once.
    (folder.parent / "breaks").unlink()
    sys.exit(255)
if "deploy/release.sh" in sys.argv[-1]:
    print("a release")
sys.exit((folder.parent / "no_internet").exists() and ("deploy/image.sh" in sys.argv[-1] or docker and "far" in (folder.parent / "no_internet").read_text()))
"""
SETTINGS = """HOST='one.example.com'
SSH_USER="etl"
CA_CERT_FILE=company-ca.pem
STATE_DB_PASSWORD='pa$s w#rd'
"""


class Computer:
    def __init__(self, work):
        self.work, self.folder = work, work / "company"
        shutil.copytree(Path(__file__).resolve().parents[1], self.folder, ignore=shutil.ignore_patterns(".git", ".env", "*.tar", "*.tar.gz"))
        (self.folder / "company-ca.pem").write_bytes(b"a certificate\n")
        (work / "note.py").write_text(NOTES)
        make = Path(shutil.which("make")).parent
        if WINDOWS:
            for name in ("ssh", "sftp", "docker"):
                (work / f"{name}.cmd").write_text(f'@"{sys.executable}" "{work / "note.py"}" {name} %*\n')
            system = Path(os.environ["SystemRoot"]) / "System32"
            path = [work, make, system]
        else:
            for name in ("ssh", "sftp", "docker"):
                (work / name).write_text(f'#!/bin/sh\nexec "{sys.executable}" "{work / "note.py"}" {name} "$@"\n')
                (work / name).chmod(0o755)
            path = [work, make, "/usr/bin", "/bin"]
        # Some shells name the computer in HOST. That is not where to deploy to.
        self.env = {**os.environ, "PATH": os.pathsep.join(map(str, path)), "HOST": "my-laptop"}

    def make(self, *goals, settings=SETTINGS, wrong=False):
        """What each call of ssh and docker was given: its arguments and its input."""
        shutil.rmtree(self.work / "calls", ignore_errors=True)
        (self.folder / ".env").write_text(settings)
        done = subprocess.run([shutil.which("make"), *goals], cwd=self.folder, env=self.env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        assert (done.returncode != 0) == wrong, f"make {' '.join(goals)}: exit {done.returncode}\n{done.stdout}"
        calls = sorted((self.work / "calls").glob("*.json"))
        return done.stdout, [(json.loads(c.read_text()), c.with_suffix(".in").read_bytes()) for c in calls]


def is_sent(call, machine, folder, *files):
    """The archive holds `files` and no others, as a server can use them."""
    arguments, archive = call
    assert arguments[-2] == machine and f"cd {folder} && tar -xmf -" in arguments[-1], arguments
    with tarfile.open(fileobj=io.BytesIO(archive)) as sent:
        names = sent.getnames()
        assert {n.split("/")[0] for n in names} == set(files), names
        assert not [n for n in names if n.rsplit("/", 1)[-1].startswith("._")], "macOS put files of its own in"
        for name in (n for n in names if n.endswith(".sh")):
            assert b"\r" not in sent.extractfile(name).read(), f"{name} has the line ends of Windows"


def says(call, machine, *words):
    assert call[0][-2] == machine, call[0]
    for word in words:
        assert word in call[0][-1], f"{word!r} is not in {call[0][-1]!r}"


def arrives(calls, machine, *files):
    """Each file is brought there with sftp, looked at and loaded."""
    is_sent(calls[0], machine, "crossdock_build/image", "deploy", ".env")
    says(calls[1], machine, "mkdir -p crossdock_build/files", *files)
    assert len(calls) == 2 + 3 * len(files), calls
    for number, file in enumerate(files):
        sent, whole, loaded = calls[2 + 3 * number:][:3]
        assert sent[0][0] == "sftp" and sent[0][-1] == machine, sent
        assert sent[1].decode().replace('"', "").split() == ["reput", file, f"crossdock_build/files/{file}"], sent
        says(whole, machine, f"bash deploy/load.sh is_whole {file}")
        says(loaded, machine, f"bash deploy/load.sh load {file}")


def main():
    with tempfile.TemporaryDirectory() as work:
        computer = Computer(Path(work).resolve())
        one = "etl@one.example.com"

        said, calls = computer.make()
        assert "make deploy " in said and "the server one.example.com" in said and not calls, said

        # Without its files the app can only come from a registry that is named.
        said, calls = computer.make("image", wrong=True)
        assert "crossdock-builder.tar.gz" in said and not calls, said
        registry = SETTINGS + "CROSSDOCK_IMAGE=registry.example.com/etl/app:latest\n"
        _, calls = computer.make("image", settings=registry)
        is_sent(calls[0], one, "crossdock_build/image", "deploy", ".env")
        says(calls[1], one, "bash deploy/image.sh")
        assert len(calls) == 2 and "BatchMode=yes" in calls[0][0], calls

        # The server does not reach it: this computer gets it for it, or a file is taken.
        (computer.work / "no_internet").write_text("there")
        _, calls = computer.make("image", settings=registry)
        both = ["registry.example.com/etl/app:latest", "registry.example.com/etl/app:latest-builder"]
        assert [c[0][-1] for c in calls[2:4]] == both and calls[2][0][:2] == ["docker", "pull"], calls
        assert calls[4][0] == ["docker", "save", "-o", "crossdock.tar", *both], calls[4]
        arrives(calls[5:], one, "crossdock.tar")
        assert not (computer.folder / "crossdock.tar").exists(), "what was downloaded for the server stays here and would be taken again"
        (computer.work / "no_internet").write_text("near and far")
        assert "crossdock.tar" in computer.make("image", settings=registry, wrong=True)[0]
        files = [computer.folder / name for name in ("crossdock.tar.gz", "crossdock-builder.tar")]
        for file in files:
            file.write_bytes(b"images")
        (computer.work / "breaks").touch()
        _, calls = computer.make("image")
        assert calls[2][0][-1] == calls[3][0][-1] == one, "it does not go on after the line broke"
        arrives(calls[:2] + calls[3:], one, *(f.name for f in files))
        (computer.work / "no_internet").unlink()
        # The same on this computer, where the images get the name that the build looks for.
        _, calls = computer.make("image", settings="HOST=localhost\n")
        name = {"": "crossdock-app:latest", "-builder": "crossdock-app:latest-builder"}
        wanted = [c for file, part in zip(files, name) for c in (["load", "-q", "-i", file.name], ["tag", f"elsewhere.example.com:5000/app:7{part}", name[part]], ["rmi", f"elsewhere.example.com:5000/app:7{part}"])]
        assert [c[0][1:] for c in calls] == wanted, calls
        for file in files:
            file.unlink()

        _, calls = computer.make("build")
        is_sent(calls[0], one, "crossdock_build/new", "deploy", "workflows", "dbt", ".env")
        says(calls[1], one, "bash deploy/build.sh crossdock")
        assert len(calls) == 2, calls

        _, calls = computer.make("deploy")
        is_sent(calls[0], one, "/opt/crossdock/incoming", "deploy", "dbt", ".env")
        says(calls[1], one, "cat > /opt/crossdock/incoming/ca.pem")
        assert calls[1][1] == b"a certificate\n"
        says(calls[2], one, "bash deploy/release.sh crossdock:latest | tar")
        says(calls[3], one, "vm-activate.sh 9096 --data-dir /opt/crossdock/hub_data")
        assert len(calls) == 4 and "--ssh-user" not in calls[3][0][-1], calls

        # Built on another machine, and with one dashboard for several servers.
        _, calls = computer.make("deploy", settings=SETTINGS + "BUILD_HOST=two.example.com\nHUB_HOSTS=01=one.example.com,02=two.example.com\n")
        is_sent(calls[2], "etl@two.example.com", "crossdock_build/release", "deploy", ".env")
        # The two sides of a pipe begin at the same time.
        ways = sorted(calls[3:5], key=lambda c: c[0][-1])
        says(ways[0], one, "tar -xzf - -C release")
        assert "docker" not in ways[0][0][-1] and ways[0][1].rstrip() == b"a release", ways[0]
        says(ways[1], "etl@two.example.com", "bash deploy/release.sh crossdock:latest")
        says(calls[-1], one, "vm-activate.sh 9096", "--ssh-user etl --remote-dir /opt/crossdock")
        _, calls = computer.make("deploy", settings=SETTINGS + "DASHBOARD=false\n")
        assert calls[-1][0][-1].endswith("vm-activate.sh -"), calls[-1]

        registry = SETTINGS + "DOCKER_REGISTRY=registry.example.com/etl\nBUILD_HOST=two.example.com\n"
        _, calls = computer.make("deploy", "IMAGE_TAG=7", settings=registry)
        assert [c for c in calls if "bash deploy/release.sh registry.example.com/etl/crossdock:7" in c[0][-1]], calls

        cluster = SETTINGS + "DOCKER_REGISTRY=registry.example.com/etl\nK8S_API_SERVER=https://k8s.example.com:6443\nK8S_TOKEN=t\n"
        _, calls = computer.make("deploy", settings=cluster)
        is_sent(calls[0], one, "crossdock_build/k8s", "deploy", ".env")
        says(calls[-1], one, "bash deploy/k8s.sh registry.example.com/etl/crossdock:latest")
        assert "Kubernetes at https://k8s.example.com:6443" in computer.make(settings=cluster)[0]

        here = "HOST=localhost\nCROSSDOCK_IMAGE=registry.example.com/etl/app:latest\n"
        for goal, wanted in {"image": [["pull", both[0]], ["pull", both[1]]], "build": [["compose", "build"]], "deploy": [["compose", "up", "-d", "--wait"]]}.items():
            _, calls = computer.make(goal, settings=here)
            assert [c[0] for c in calls] == [["docker", *w] for w in wanted], calls

        _, calls = computer.make("rollback")
        says(calls[-1], one, "vm-activate.sh --rollback previous 9096")
        _, calls = computer.make("rollback", "ROLLBACK_TAG=5")
        says(calls[-1], one, "vm-activate.sh --rollback 5 9096")
        assert "Only a server" in computer.make("rollback", settings=here, wrong=True)[0]

        # To build it need not be known yet where the app will run.
        _, calls = computer.make("build", settings="BUILD_HOST=two.example.com\nSSH_USER=etl\n")
        says(calls[-1], "etl@two.example.com", "bash deploy/build.sh crossdock")

        for settings, missing in {"SSH_USER=etl\n": "HOST", "HOST=one.example.com\nK8S_API_SERVER=https://k8s\n": "K8S_TOKEN"}.items():
            said, calls = computer.make("deploy", settings=settings, wrong=True)
            assert missing in said and not calls, said
    print("ok")


if __name__ == "__main__":
    main()
