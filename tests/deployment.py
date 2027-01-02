#!/usr/bin/env python3
"""Deploys the app as a company would, with the Makefile of this folder: to two servers, with
compose, to this computer and to Kubernetes; and tries loads, dbt, a new version, a wrong setting,
the way back, and what happens when things go away. The first server has docker and builds, the
second is an old Linux without it, the computer that make runs on has only make, ssh and tar, and
none of them reaches the internet.

    deployment.py [IMAGE] [--only servers,compose,computer,kubernetes,helm]

IMAGE and IMAGE-builder are fetched if they are not here; without IMAGE the ones that `make image`
has brought here are tried. Needs docker, and kind, kubectl and
helm for Kubernetes. Everything it starts is called `try-...` and is removed.
"""
import argparse, base64, json, os, re, shutil, subprocess, tempfile, time
from pathlib import Path

from hub import Api

ROOT = Path(__file__).resolve().parents[1]
ROWS = 200_000
WHOLE = f"{ROWS}\t{ROWS * (ROWS + 1) // 2}\t{ROWS}"
REGISTRY = "localhost:5005"
PUBLISHED = f"{REGISTRY}/published/crossdock:latest"
# A server that also builds. Its files are in a volume, because they cannot lie on top of others.
SERVER = """FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server docker.io iptables procps ca-certificates && rm -rf /var/lib/apt/lists/* \\
 && useradd -m -d /srv/etl -s /bin/bash -G docker etl && mkdir -p /run/sshd /opt/crossdock /srv/etl/.ssh && chown etl /opt/crossdock
RUN printf '{"insecure-registries": ["try-registry:5000"]}' > /etc/docker/daemon.json
COPY key /srv/etl/.ssh/id_ed25519
COPY key.pub /srv/etl/.ssh/authorized_keys
RUN chown -R etl /srv/etl/.ssh && chmod 700 /srv/etl/.ssh && chmod 600 /srv/etl/.ssh/*
VOLUME /var/lib/docker
CMD rm -f /run/docker.pid /run/containerd/containerd.pid /run/docker/containerd/containerd.pid; dockerd >/var/log/docker.log 2>&1 & exec /usr/sbin/sshd -D
"""
# One that only runs the app, with a Linux from 2019.
OLD_SERVER = """FROM mirror.gcr.io/library/almalinux:8
# The packages are signed, so http does, also where a proxy opens https.
RUN sed -i -e 's/^mirrorlist/#&/' -e 's,^# *baseurl=https,baseurl=http,' /etc/yum.repos.d/*.repo \\
 && dnf install -y --setopt=install_weak_deps=0 openssh-server procps-ng tar && dnf clean all && ssh-keygen -A \\
 && useradd -m -d /srv/etl -s /bin/bash etl && mkdir -p /opt/crossdock /srv/etl/.ssh && chown etl /opt/crossdock && rm -f /run/nologin
COPY key.pub /srv/etl/.ssh/authorized_keys
RUN chown -R etl /srv/etl/.ssh && chmod 700 /srv/etl/.ssh && chmod 600 /srv/etl/.ssh/*
CMD ["/usr/sbin/sshd", "-D"]
"""
DEVELOPER = """FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends make openssh-client && rm -rf /var/lib/apt/lists/*
"""


def run(*command, text=None, cwd=None, wrong=False, quiet=False):
    """The output of a command that has to go well, or with `wrong` has to fail."""
    done = subprocess.run([str(c) for c in command], input=text, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if (done.returncode != 0) != wrong:
        print(done.stdout[-6000:])
        raise AssertionError(f"{' '.join(map(str, command))[:200]}: exit {done.returncode}")
    if not quiet:
        print("".join(f"      | {l}\n" for l in done.stdout.splitlines()[-6:]), end="", flush=True)
    return done.stdout


def quiet(*command, **how):
    return run(*command, quiet=True, **how).strip()


def fetched(image):
    """Where images come from refuses or breaks off now and then, and is there again soon after."""
    for pause in (5, 15, 30, 60, 0):
        if subprocess.run(["docker", "image", "inspect", image], capture_output=True).returncode == 0 or subprocess.run(["docker", "pull", "-q", image]).returncode == 0:
            return
        time.sleep(pause)
    raise AssertionError(f"cannot get {image}")


def address(container):
    return quiet("docker", "inspect", "-f", "{{(index .NetworkSettings.Networks \"try\").IPAddress}}", container)


class Trial:
    def __init__(self, image):
        self.places, self.make_with = {}, ["make"]
        self.image, self.work = image, Path(tempfile.mkdtemp(prefix="try-"))
        self.company = self.work / "company"
        shutil.copytree(ROOT, self.company, ignore=shutil.ignore_patterns(".git", ".env", "tests"))
        # The examples as its own workflows: this also tries that each can be built.
        shutil.copytree(ROOT / "workflows/examples", self.company / "workflows", dirs_exist_ok=True)

    def step(self, what):
        print(f"==> {time.strftime('%H:%M:%S')} {what}", flush=True)

    # ── What a company has already: databases, a registry, servers ──

    def surroundings(self):
        self.step("databases and a registry with a login")
        quiet("docker", "network", "create", "--internal", "try")
        for image in [self.image, f"{self.image}-builder", "postgres:17-alpine", "clickhouse/clickhouse-server:latest", "httpd:2-alpine", "registry:2", "ubuntu:24.04"]:
            fetched(image)
        quiet("docker", "run", "-d", "--name", "try-postgres", "--network", "try", "-e", "POSTGRES_PASSWORD=pw", "postgres:17-alpine")
        quiet("docker", "run", "-d", "--name", "try-clickhouse", "--network", "try", "-e", "CLICKHOUSE_PASSWORD=pw", "clickhouse/clickhouse-server:latest")
        (self.work / "auth").mkdir()
        password = quiet("docker", "run", "--rm", "--entrypoint", "htpasswd", "httpd:2-alpine", "-Bbn", "etl", "pa$s w#rd").splitlines()[-1]
        (self.work / "auth/htpasswd").write_text(password + "\n")
        quiet("docker", "run", "-d", "--name", "try-registry", "-p", "127.0.0.1:5005:5000", "-v", f"{self.work}/auth:/auth:ro", "-e", "REGISTRY_AUTH=htpasswd",
              "-e", "REGISTRY_AUTH_HTPASSWD_REALM=try", "-e", "REGISTRY_AUTH_HTPASSWD_PATH=/auth/htpasswd", "registry:2")
        quiet("docker", "network", "connect", "try", "try-registry")
        Api.until(lambda: subprocess.run(["docker", "exec", "try-postgres", "psql", "-h", "127.0.0.1", "-U", "postgres", "-c", "select 1"], capture_output=True).returncode == 0, 90, "Postgres did not start")
        Api.until(lambda: subprocess.run(["docker", "exec", "try-clickhouse", "clickhouse-client", "--password", "pw", "-q", "select 1"], capture_output=True).returncode == 0, 90, "ClickHouse did not start")
        self.postgres(f"create table orders as select g::int8 id, md5(g::text) as name from generate_series(1, {ROWS}) g; alter table orders add primary key (id); create database state;")
        Api.until(lambda: subprocess.run(["curl", "-s", "-o", "/dev/null", f"http://{REGISTRY}/v2/"]).returncode == 0, 60, "the registry did not start")
        quiet("docker", "login", REGISTRY, "-u", "etl", "--password-stdin", text="pa$s w#rd")
        self.settings()

    def publish(self):
        """The app in a registry of the company, and no longer on this machine."""
        for part in ("", "-builder"):
            quiet("docker", "tag", f"{self.image}{part}", f"{PUBLISHED}{part}")
            quiet("docker", "push", "-q", f"{PUBLISHED}{part}")
            quiet("docker", "rmi", f"{PUBLISHED}{part}")

    def postgres(self, sql):
        return quiet("docker", "exec", "-i", "try-postgres", "psql", "-U", "postgres", "-qtA", "-v", "ON_ERROR_STOP=1", text=sql.replace("; ", ";\n"))

    def clickhouse(self, sql):
        return quiet("docker", "exec", "try-clickhouse", "clickhouse-client", "--password", "pw", "-q", sql)

    def settings(self, **more):
        lines = {
            "STATE_DB": f"postgres://postgres:pw@{address('try-postgres')}:5432/state?ssl_mode=disable",
            "CONNECTION_POSTGRES__SHOP": f"postgres://postgres:pw@{address('try-postgres')}:5432/postgres?ssl_mode=disable",
            "CONNECTION_CLICKHOUSE__DW": f"clickhouse://default:pw@{address('try-clickhouse')}:8123/default?secure=false",
            "REGISTRY_USERNAME": "etl", "REGISTRY_PASSWORD": "'pa$s w#rd'", **self.places, **more}
        (self.company / ".env").write_text("".join(f"{k}={v}\n" for k, v in lines.items()))

    def make(self, *goals, **how):
        return run(*self.make_with, "--no-print-directory", *goals, cwd=self.company, **how)

    def build(self):
        self.step("make build")
        return re.search(r"Built \S+:(\S+)\. ", self.make("build"))[1]

    # ── Loads through the dashboard ──

    def launch(self, api, name, host, slow=False, nodes=1):
        """Copies the table; slowly, it takes about half a minute."""
        table = f"copy_{name}"
        tables = [{"source": "public.orders", "target": table, **({"filter": "(id % 8 <> 0 or pg_sleep(0.001) is not null)"} if slow else {})}]
        status, answer = api.ask("/launch", {"run_name": name, "workflow": "full_refresh_any__any__BT", "host_id": host, "nodes": nodes,
                                             "params": {"source": "postgres:shop", "target": "clickhouse:dw", "tables": json.dumps(tables)}})
        assert status in (200, 201, 202), f"{name} was not started: {answer}"
        begun = lambda: next((l for l in api.get("/launch")["launches"] if l["launch_id"] == answer["launch_id"] and l["finished_at"]), None)
        started = api.until(begun, 60, f"{name} is still being started")
        assert started["status"] == "success", f"{name} was not started: {started['error_text']}"

    def arrived(self, api, name, seconds=240):
        ended = api.ended(name, seconds)
        assert "completed" in {r["status"] for r in ended}, [(r["node_id"], r["status"], r.get("error")) for r in ended]
        found = self.clickhouse(f"SELECT count(), sum(toInt64(id)), uniqExact(id) FROM copy_{name}")
        assert found == WHOLE, f"{name}: {found}"
        print(f"      {name}: every row is there once", flush=True)

    def looks_right(self, api, hosts):
        """The company's own workflows are in it, and the dashboard's page is."""
        api.awake(120)
        names = json.dumps(api.get("/workflows"))
        missing = [f.stem for f in (ROOT / "workflows/examples").glob("*.sql") if f.stem not in names]
        missing += [n for n in ("orders_with_tax", "customer_overview", "invoice_lines", "aircraft_repairs", "passenger_flights") if n not in names]
        assert not missing, f"the company's workflows are missing: {missing}"
        found = {h["host_id"] for h in api.get("/hosts")["hosts"]}
        assert found == hosts, f"hosts {found}"
        assert "<title>" in quiet("curl", "-sf", f"{api.address}/ui"), "there is no page"

    def silver_and_gold(self, api):
        self.step("dbt, which nobody installed there")
        self.clickhouse("DROP DATABASE IF EXISTS silver SYNC")
        self.clickhouse("DROP DATABASE IF EXISTS gold SYNC")
        for table, columns in {"orders": "customer_id, 'paid' AS status, 10.5 AS amount, now() AS ordered_at", "customers": "'Ann' AS name, 'DE' AS country"}.items():
            self.clickhouse("CREATE DATABASE IF NOT EXISTS bronze")
            self.clickhouse(f"CREATE TABLE IF NOT EXISTS bronze.{table} ORDER BY id AS SELECT number AS id, {columns.replace('customer_id', 'number AS customer_id')}, now() AS changed_at FROM numbers(100)")
        status, answer = api.ask("/launch", {"run_name": "silver_and_gold", "workflow": "dbt_warehouse__warehouse__BT", "host_id": "local", "nodes": 1, "params": {"target": "clickhouse:dw"}})
        assert status in (200, 201, 202), f"dbt was not started: {answer}"
        ended = api.ended("silver_and_gold", 240)
        assert "completed" in {r["status"] for r in ended}, [(r["status"], r.get("error")) for r in ended]
        gold = self.clickhouse("SELECT concat(database, '.', name) FROM system.tables WHERE name = 'sales_by_day'")
        assert self.clickhouse(f"SELECT sum(orders), sum(revenue) FROM {gold}") == "100\t1050", "gold is wrong"

    # ── Two servers ──

    def servers(self):
        self.step("two servers")
        context = self.work / "server"
        context.mkdir()
        quiet("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", self.work / "key")
        for f in ("key", "key.pub"):
            shutil.copy(self.work / f, context)
        (context / "Dockerfile").write_text(SERVER)
        quiet("docker", "build", *os.environ.get("BUILD_OPTIONS", "").split(), "-q", "-t", "try-server", context)
        (context / "Dockerfile").write_text(OLD_SERVER)
        quiet("docker", "build", *os.environ.get("BUILD_OPTIONS", "").split(), "-q", "-t", "try-old-server", context)
        servers = ("try-server-1", "try-server-2")
        quiet("docker", "run", "-d", "--init", "--privileged", "--name", servers[0], "--hostname", servers[0], "--network", "try", "try-server")
        quiet("docker", "run", "-d", "--init", "--name", servers[1], "--hostname", servers[1], "--network", "try", "try-old-server")
        quiet("docker", "build", *os.environ.get("BUILD_OPTIONS", "").split(), "-q", "-t", "try-developer", "-", text=DEVELOPER)
        quiet("docker", "run", "-d", "--init", "--name", "try-developer", "--network", "try", "-v", f"{self.work}:{self.work}", "-w", self.company, "try-developer", "sleep", "infinity")
        self.make_with = ["docker", "exec", "try-developer", "make"]
        Api.until(lambda: subprocess.run(["docker", "exec", servers[0], "docker", "info"], capture_output=True).returncode == 0, 60, "docker did not start on the first server")
        for name in (*servers, "try-developer"):
            quiet("docker", "exec", name, "timeout", "5", "bash", "-c", "exec 3<>/dev/tcp/1.1.1.1/443", wrong=True)
        one, two = address("try-server-1"), address("try-server-2")
        self.places = {"HOST": one, "SSH_USER": "etl", "SSH_KEY": self.work / "key", "DEPLOY_DIR": "/opt/crossdock"}
        self.settings()

        self.step("a server without docker, and no other machine named that builds: it says what to do")
        self.settings(HOST=two)
        assert "set BUILD_HOST" in self.make("build", wrong=True)
        self.settings()
        self.step("make build without the app: it says what to do")
        assert "make image" in self.make("build", wrong=True)
        self.step("make image: it says what to do, and takes the files that lie there, whatever their images are called")
        assert "crossdock.tar.gz" in self.make("image", wrong=True)
        files = {self.company / f"crossdock{part}.tar": f"{self.image}{part}" for part in ("", "-builder")}
        for file, image in files.items():
            quiet("docker", "tag", image, f"try-elsewhere:{file.stem}")
            quiet("docker", "save", "-o", file, f"try-elsewhere:{file.stem}")
        self.make("image")
        for file in files:
            file.unlink()
        first = self.build()

        self.step("make deploy")
        self.make("deploy")
        api = Api(f"http://{one}:9096")
        self.looks_right(api, {"local"})
        self.launch(api, "one_server", "local")
        self.arrived(api, "one_server")

        self.silver_and_gold(api)

        self.step("a new version while a load is running")
        self.launch(api, "through_a_deployment", "local", slow=True)
        api.until(lambda: api.nodes("through_a_deployment"), 60, "the load did not start")
        # This time through a registry, which has the app too.
        self.publish()
        self.settings(DOCKER_REGISTRY="try-registry:5000/etl", CROSSDOCK_IMAGE="try-registry:5000/published/crossdock:latest")
        assert self.make("image").count("is on try-server-1") == 2
        second = self.build()
        assert second != first
        self.make("deploy")
        api.awake(60)
        assert api.nodes("through_a_deployment"), "the load is gone, or was over too early"
        self.arrived(api, "through_a_deployment")

        self.step("a wrong password: nothing may change")
        self.settings(STATE_DB=f"postgres://postgres:wrong@{address('try-postgres')}:5432/state?ssl_mode=disable")
        said = self.make("deploy", wrong=True)
        assert "nothing was activated" in said
        self.settings()
        api.awake(10)
        self.launch(api, "after_the_wrong_one", "local")
        self.arrived(api, "after_the_wrong_one")

        self.step("the version before")
        self.make("rollback")
        assert quiet("docker", "exec", "try-server-1", "cat", "/opt/crossdock/releases/CURRENT") == first
        self.launch(api, "after_the_way_back", "local")
        self.arrived(api, "after_the_way_back")

        self.step("both servers with one dashboard")
        everything = f"01={one},02={two}"
        self.settings(HOST=two, BUILD_HOST=one, DASHBOARD="false")
        assert "hub not restarted" in self.make("deploy")
        quiet("docker", "exec", "try-server-2", "pgrep", "-f", "crossdock serve", wrong=True)
        self.settings(HUB_HOSTS=everything)
        self.make("deploy")
        self.looks_right(api, {"01", "02"})
        for host in ("01", "02"):
            self.launch(api, f"on_{host}", host, slow=True)
        for host in ("01", "02"):
            api.until(lambda host=host: api.nodes(f"on_{host}"), 60, f"nothing is running on {host}")
        there = quiet("docker", "exec", "try-server-2", "pgrep", "-af", "crossdock --workflow|--node-id|on_02")
        assert there, "the load does not run on the second server"
        for host in ("01", "02"):
            self.arrived(api, f"on_{host}")

        self.step("the second server goes away and comes back")
        self.launch(api, "server_gone", "02", slow=True)
        api.until(lambda: api.nodes("server_gone"), 60, "the load did not start")
        quiet("docker", "restart", "-t", "1", "try-server-2")
        api.awake(20)
        # Until it takes logins a load on it is refused, and the dashboard says so.
        reached = ["docker", "exec", "try-server-1", "bash", "-c", f"exec 3<>/dev/tcp/{two}/22"]
        api.until(lambda: subprocess.run(reached, capture_output=True).returncode == 0, 60, "the server did not come back")
        self.launch(api, "server_back", "02")
        self.arrived(api, "server_back")

        self.step("make deploy to the second server, with a dashboard of its own")
        # One server has one dashboard: the shared one would fetch what this one is waiting for.
        quiet("docker", "exec", "try-server-1", "pkill", "-f", "crossdock serve")
        self.settings(HOST=two, BUILD_HOST=one, HUB_PORT=9097)
        self.make("deploy")
        api = Api(f"http://{two}:9097")
        self.looks_right(api, {"local"})
        self.launch(api, "old_server", "local")
        self.arrived(api, "old_server")
        self.silver_and_gold(api)
        for name in (*servers, "try-developer"):
            quiet("docker", "rm", "-f", "-v", name)
        self.places, self.make_with = {}, ["make"]

    # ── One machine with compose ──

    def compose(self):
        self.step("docker compose, without any settings")
        (self.company / ".env").unlink()
        ask = ["docker", "compose", "-p", "try-compose"]
        env = f"CROSSDOCK_IMAGE={self.image}\nHUB_PORT=9196\n"
        (self.work / "compose.env").write_text(env)
        ask += ["--env-file", self.work / "compose.env"]
        quiet(*ask, "up", "-d", cwd=self.company)
        api = Api("http://127.0.0.1:9196")
        api.awake(60)
        assert "<title>" in quiet("curl", "-sf", f"{api.address}/ui")
        quiet(*ask, "down", "-v", cwd=self.company)

        self.step("docker compose, with settings and the company's workflows")
        self.settings()
        with open(self.company / ".env", "a") as f:
            f.write(env)
        ask = ask[:4]
        quiet(*ask, "up", "-d", "--build", cwd=self.company)
        quiet("docker", "network", "connect", "try", "try-compose-hub-1")
        self.looks_right(api, {"local"})
        self.launch(api, "compose", "local", slow=True)
        api.until(lambda: api.nodes("compose"), 60, "the load did not start")
        self.step("stopped while a load is running, and started again")
        quiet(*ask, "stop", cwd=self.company)
        quiet(*ask, "start", cwd=self.company)
        api.awake(90)
        found = api.get("/history/completed?range_secs=3600")["runs"]
        assert any(r["run_name"] == "compose" for r in found), "the history is gone"
        # The dashboard starts it again by itself.
        completed = lambda: any(r["run_name"] == "compose" and r["status"] == "completed" for r in api.get("/history/completed?range_secs=3600")["runs"])
        api.until(completed, 240, "the load did not go on")
        self.arrived(api, "compose")
        quiet(*ask, "down", "-v", cwd=self.company)

    def computer(self):
        self.step("make image, build and deploy on this computer")
        self.publish()
        self.places = {"HOST": "localhost", "HUB_PORT": 9196, "CROSSDOCK_IMAGE": PUBLISHED, "COMPOSE_PROJECT_NAME": "try-computer"}
        # The state is in a file: the network of the databases is joined only after the start.
        self.settings(STATE_DB="sqlite:state/state.db")
        for goal in ("image", "build", "deploy"):
            self.make(goal)
        quiet("docker", "network", "connect", "try", "try-computer-hub-1")
        api = Api("http://127.0.0.1:9196")
        self.looks_right(api, {"local"})
        self.launch(api, "computer", "local")
        self.arrived(api, "computer")
        quiet("docker", "compose", "down", "-v", cwd=self.company)

    # ── Kubernetes ──

    def here(self):
        """Built on this machine, on top of the app in a registry, and pushed there."""
        self.publish()
        return {"BUILD_HOST": "localhost", "DOCKER_REGISTRY": f"{REGISTRY}/etl", "CROSSDOCK_IMAGE": PUBLISHED}

    def cluster(self):
        self.step("a cluster")
        (self.work / "kind.yaml").write_text("""kind: Cluster
apiVersion: kind.x-k8s.io/v1alpha4
nodes: [{role: control-plane}, {role: worker}]
containerdConfigPatches:
  - |-
    [plugins."io.containerd.cri.v1.runtime"]
      restrict_oom_score_adj = true
""")
        image = ["--image", os.environ["KIND_IMAGE"]] if os.environ.get("KIND_IMAGE") else []
        run("kind", "create", "cluster", "--name", "try", *image, "--config", self.work / "kind.yaml", "--wait", "180s", "--kubeconfig", self.work / "kubeconfig")
        for node in quiet("kind", "get", "nodes", "--name", "try").split():
            quiet("docker", "network", "connect", "try", node)
            quiet("docker", "exec", "-i", node, "sh", "-c", f"mkdir -p /etc/containerd/certs.d/{REGISTRY} && cat > /etc/containerd/certs.d/{REGISTRY}/hosts.toml", text='[host."http://try-registry:5000"]\n')

    def kubectl(self, *command, **how):
        return quiet("kubectl", "--kubeconfig", self.work / "kubeconfig", *command, **how)

    def pods(self, namespace, name):
        """The pods of a load that run now."""
        return [p["metadata"]["name"] for p in json.loads(self.kubectl("-n", namespace, "get", "pods", "-o", "json"))["items"]
                if name in json.dumps(p["spec"]) and "deletionTimestamp" not in p["metadata"] and p["status"]["phase"] == "Running" and "hub" not in p["metadata"]["name"]]

    def loads_in_pods(self, api, namespace, hub):
        self.looks_right(api, {"k8s"})
        self.launch(api, f"{namespace}_pods", "k8s", nodes=2)
        self.arrived(api, f"{namespace}_pods")

        self.step("a pod is deleted while it loads")
        name = f"{namespace}_deleted"
        self.launch(api, name, "k8s", slow=True, nodes=2)
        api.until(lambda: self.pods(namespace, name), 120, "no pod was started")
        time.sleep(8)
        for pod in self.pods(namespace, name)[-1:]:
            self.kubectl("-n", namespace, "delete", "pod", pod, "--grace-period=0", "--force")
        self.arrived(api, name, 400)

        self.step("the dashboard's pod is deleted while a load runs")
        name = f"{namespace}_alone"
        self.launch(api, name, "k8s", slow=True)
        api.until(lambda: self.pods(namespace, name), 120, "no pod was started")
        self.kubectl("-n", namespace, "delete", "pod", "-l", hub)
        api.awake(180)
        self.arrived(api, name, 400)

        self.step("stopped from the dashboard")
        name = f"{namespace}_stopped"
        self.launch(api, name, "k8s", slow=True)
        nodes = api.until(lambda: api.nodes(name), 120, "no pod was started")
        for node in nodes:
            api.get("/control/kill", {"target": "node", "id": node, "mode": "graceful"})
        api.until(lambda: not self.pods(namespace, name), 120, "its pod goes on")
        left = [p for p in json.loads(self.kubectl("-n", namespace, "get", "pods", "-o", "json"))["items"] if name in json.dumps(p["spec"]) and p["status"]["phase"] in ("Pending", "Running") and "deletionTimestamp" not in p["metadata"]]
        assert not left, "a pod was started again after the load was stopped"

    def kubernetes(self):
        self.cluster()
        self.step("make deploy, to the cluster")
        self.kubectl("create", "namespace", "etl")
        self.kubectl("-n", "etl", "create", "serviceaccount", "crossdock")
        # What the dashboard needs is what the chart gives it; to deploy takes some more.
        self.kubectl("-n", "etl", "create", "rolebinding", "crossdock", "--clusterrole=admin", "--serviceaccount=etl:crossdock")
        self.kubectl("create", "clusterrole", "try-look", "--verb=get,list", "--resource=namespaces,storageclasses.storage.k8s.io")
        self.kubectl("create", "clusterrolebinding", "try-look", "--clusterrole=try-look", "--serviceaccount=etl:crossdock")
        config = json.loads(self.kubectl("config", "view", "--raw", "-o", "json"))["clusters"][0]["cluster"]
        (self.work / "cluster.pem").write_bytes(base64.b64decode(config["certificate-authority-data"]))
        self.places = {"K8S_API_SERVER": config["server"], "K8S_TOKEN": self.kubectl("-n", "etl", "create", "token", "crossdock", "--duration=8h"), "K8S_NAMESPACE": "etl",
                       "K8S_CA_FILE": self.work / "cluster.pem", "K8S_RUN_CPU_REQUEST": "100m", "K8S_RUN_MEMORY_REQUEST": "256Mi", "K8S_RUN_STORAGE_REQUEST": "100Mi", **self.here()}
        self.settings()
        self.tag = self.build()
        self.make("deploy")
        node = Api(f"http://{address('try-control-plane')}:30090")
        self.loads_in_pods(node, "etl", "app=crossdock-hub")

        self.step("a wrong password: the dashboard stays as it is")
        self.settings(STATE_DB=f"postgres://postgres:wrong@{address('try-postgres')}:5432/state?ssl_mode=disable")
        assert "NOT deployed" in self.make("deploy", wrong=True)
        node.awake(10)
        self.settings()
        self.kubectl("delete", "namespace", "etl")

    def helm(self):
        if not (self.work / "kubeconfig").exists():
            self.cluster()
            self.places = self.here()
            self.settings()
            self.tag = self.build()
        self.step("helm install")
        self.places = {"K8S_RUN_CPU_REQUEST": "100m", "K8S_RUN_MEMORY_REQUEST": "256Mi", "K8S_RUN_STORAGE_REQUEST": "100Mi"}
        self.settings()
        (self.work / "app.env").write_text(quiet("sh", "deploy/env.sh", "app", cwd=self.company))
        self.kubectl("create", "namespace", "chart")
        self.kubectl("-n", "chart", "create", "secret", "docker-registry", "pull", f"--docker-server={REGISTRY}", "--docker-username=etl", "--docker-password=pa$s w#rd")
        chart = ["helm", "--kubeconfig", self.work / "kubeconfig", "-n", "chart"]
        options = ["--set", f"image={REGISTRY}/etl/crossdock:{self.tag}", "--set", "imagePullSecret=pull", "--set", "service.type=NodePort", "--set", "service.nodePort=30190",
                   "--set-file", f"settings.env={self.work / 'app.env'}", "--wait", "--timeout", "5m"]
        run(*chart, "install", "crossdock", self.company / "deploy/helm", *options)
        node = Api(f"http://{address('try-control-plane')}:30190")
        labels = json.loads(self.kubectl("-n", "chart", "get", "deployments", "-o", "json"))["items"][0]["spec"]["selector"]["matchLabels"]
        self.loads_in_pods(node, "chart", ",".join(f"{k}={v}" for k, v in labels.items()))
        self.step("helm upgrade and uninstall")
        run(*chart, "upgrade", "crossdock", self.company / "deploy/helm", *options, "--set", "hub.resources.limits.memory=1Gi")
        node.awake(60)
        run(*chart, "uninstall", "crossdock", "--wait")

    def close(self):
        subprocess.run(["kind", "delete", "cluster", "--name", "try"], capture_output=True) if shutil.which("kind") else None
        found = subprocess.run(["docker", "ps", "-aq", "--filter", "name=^try-"], capture_output=True, text=True).stdout.split()
        subprocess.run(["docker", "rm", "-f", "-v", *found], capture_output=True) if found else None
        subprocess.run(["docker", "network", "rm", "try"], capture_output=True)
        shutil.rmtree(self.work, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("image", nargs="?", default="crossdock-app:latest")
    parser.add_argument("--only", default="servers,compose,computer,kubernetes,helm")
    args = parser.parse_args()
    trial = Trial(args.image)
    try:
        trial.surroundings()
        for part in args.only.split(","):
            getattr(trial, part)()
        print("==> Deployed and tried")
    except BaseException:
        for name in subprocess.run(["docker", "ps", "-a", "--filter", "name=^try-", "--format", "{{.Names}}"], capture_output=True, text=True).stdout.split():
            if not any(n in name for n in ("control-plane", "worker", "postgres", "clickhouse", "registry")):
                print(f"── {name}\n" + subprocess.run(["docker", "logs", "--tail", "25", name], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True).stdout)
        if (trial.work / "kubeconfig").exists():
            print(subprocess.run(["kubectl", "--kubeconfig", str(trial.work / "kubeconfig"), "get", "pods,events", "-A"], capture_output=True, text=True).stdout[-5000:])
        raise
    finally:
        trial.close()


if __name__ == "__main__":
    main()
