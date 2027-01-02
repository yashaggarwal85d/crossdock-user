# Install and update

Everything the app needs to know about your company is in one file, `.env`. Copy `.env.example` and go through its first part, which is what a first deployment needs. The second part is optional.

- With a complete `.env`, nothing is asked.
- What is missing, the dashboard asks on its first page and `make` asks in the terminal. Each answer is tried at once, before it is saved.
- The order, first match wins: command line, process environment, `.env`, `config.toml`, built-in value.
- Put values with spaces, `$`, `#` or quotes in `'single quotes'`. Never commit the file; git ignores it.

## A small example

```bash
TIMEZONE=America/Chicago
HUB_USERNAME=admin
HUB_PASSWORD=env:HUB_PW                      # any password may say where it is kept instead
HUB_VIEWER_USERNAME=team
HUB_VIEWER_PASSWORD=env:HUB_VIEWER_PW
STATE_DB=postgres://etl@db.example.com:5432/etl?ssl_mode=require
STATE_DB_PASSWORD=file:/run/secrets/state
CONNECTION_STORE=cyberark                    # connections are looked up in CyberArk
CYBERARK_URL=https://vault.example.com
CYBERARK_USERNAME=svc_etl
CYBERARK_PASSWORD=file:/run/secrets/cyberark
```

`STATE_DB` is where resume points, watermarks and failed items are kept. Use a database that everyone shares if you have one (Postgres, MySQL, SQL Server or Oracle; the tables are created on first use). Without it the app keeps them in a file.

### Two logins

| Login | May | Settings | Built in |
| --- | --- | --- | --- |
| administrator | everything | `HUB_USERNAME`, `HUB_PASSWORD` | `rustuseradmin` / `rustuseradmin` |
| viewer | see what runs, the load plans and the loaded tables; no Settings, no assistant, and nothing that starts, stops or changes | `HUB_VIEWER_USERNAME`, `HUB_VIEWER_PASSWORD` | `rustuser` / `rustuser` |

The server itself refuses a viewer, not only the page. Change both passwords before others can reach the dashboard: everybody who has this program knows the built-in ones.

## Deploy

```bash
make image     # bring the app, two files in this folder, to the machine that builds
make build     # put your workflows/ and dbt/ into it
make deploy    # start it where .env says
```

`make deploy` finds out from `.env` what the target is:

| In `.env` | Target |
| --- | --- |
| `HOST=etl01.example.com` | that server, over ssh |
| `HOST=localhost` | this computer, in a container |
| `K8S_API_SERVER=https://...` | that Kubernetes cluster |

One `.env` is one target. For another server or cluster, copy the folder and give it an `.env` of its own. `make` alone says where the `.env` of a folder points.

Three machines have a part in it. The second and the third can be the same one:

| Machine | In `.env` | Needs |
| --- | --- | --- |
| Yours (Windows, macOS or Linux), where you run `make` | | `make`. It uses `ssh`, `sftp` and `tar`, which are part of all three. |
| The one that builds | `BUILD_HOST` (without it: `HOST`, which then needs Docker) | Docker, and a login over ssh that may use it (group `docker`). `localhost` is your computer, if that is not Windows. |
| The server that runs the app | `HOST` | A 64-bit Linux from about 2018 on, a login over ssh, and a folder it owns (`DEPLOY_DIR`). No Docker. |
| or a Kubernetes cluster | `K8S_API_SERVER` | A registry in your network that it takes images from. |

`make` asks for what is missing in `.env`. On Windows it only names it.

For a newer version of the app: put its two files in place of the old ones, `git pull` if this folder comes from git, then the same three commands. Your `.env`, `workflows/` and `dbt/` stay as they are.

### The files of the app

The app comes as two files:

| File | Size |
| --- | --- |
| `crossdock.tar.gz` | about 0.3 GB |
| `crossdock-builder.tar.gz` | about 0.9 GB |

Put both into this folder, next to the `Makefile`, and run `make image`. The names have to stay as they are, but something may have unpacked them to `.tar`: that does too. Nothing is downloaded, here or later, so no machine needs the internet.

The files go to the machine that builds with `sftp`, into the folder `crossdock_build` of the login there (`BUILD_DIR` in `.env` says another one), where about 1.5 GB have to be free. If the connection breaks, `make` goes on where it was; if it still does not get through, run `make image` again and it goes on from there. What has arrived is checked before Docker gets it. Where `sftp` is not allowed, each file goes in one piece over `ssh`.

If your company keeps the app in a registry of its own, set `CROSSDOCK_IMAGE` to its name there, and leave the files out. The second one has to be there under the same name with `-builder` at the end.

## A server

```bash
# .env
HOST=etl01.example.com
SSH_USER=svc_etl
DEPLOY_DIR=/opt/crossdock
BUILD_HOST=build01.example.com    # only if another machine builds
SSH_KEY=~/.ssh/etl_ed25519        # optional
```

`make build` sends `workflows/` and `dbt/` to the machine that builds and puts them into the app there, without a network. `make deploy` takes the program out of the image, and dbt with all it needs, about 120 MB together, and brings both to the server. If another machine has built, they go through your computer, so the two need not reach each other.

The app runs on the server as a program of its own and not in a container, so that loads outlive a deployment: those that are running keep their program, and the new one is used from the next start on. After a restart of the server, start the dashboard with `bash /opt/crossdock/deploy/hub-restart.sh`, or put that into the crontab of the login: `@reboot bash /opt/crossdock/deploy/hub-restart.sh`.

`make rollback` goes back to the release before. `make rollback ROLLBACK_TAG=...` takes a certain one; `releases/` on the server has their names.

If the server has no Docker, name one that has it as `BUILD_HOST`. `make image` and `make build` then only touch that one, and `make deploy` brings the finished program to the server.

### One dashboard for several servers

Each server has its own folder and `.env`, and normally its own dashboard. If one dashboard is to start and show the loads of all of them:

```bash
# .env of every other server, deployed first
HOST=etl02.example.com
DASHBOARD=false

# .env of the server with the dashboard
HOST=etl01.example.com
HUB_HOSTS=01=etl01.example.com,02=etl02.example.com
HUB_SSH_KEY=/opt/crossdock/.ssh/hub_key      # optional: the key it uses for the others
```

The file of `HUB_SSH_KEY` has to be on the server with the dashboard: copy it there yourself once, readable only for `SSH_USER`. Servers that share a `STATE_DB` share the load plans too, so let only one of them have a dashboard.

## This computer

With `HOST=localhost` the app runs in a container. After `make image`, and without workflows of your own, this does the same:

```bash
docker compose up -d                         # http://localhost:9096/ui
MEMORY=4g CPUS=2 docker compose up -d        # with limits: loads get slower, and are not killed
```

`docker compose down` stops the loads as well: they finish what is in hand and note how far they came. When it starts again, they go on there by themselves. The same happens with `make deploy`.

Without containers, on Linux: `crossdock serve --bind 0.0.0.0:9096 --data-dir hub_data`. With the built-in password the dashboard only answers the machine it runs on, unless you give an address.

## Kubernetes

Needs Kubernetes 1.27 or newer. In `.env` are `K8S_API_SERVER`, `K8S_TOKEN`, `DOCKER_REGISTRY` with its login, and in `BUILD_HOST` a machine with Docker: it builds the image, pushes it, and talks to the cluster with the tools of the image. Or with Helm:

```bash
helm install extractor deploy/helm \
  --set image=registry.example.com/etl/crossdock:1 \
  --set-file settings.env=.env
```

The dashboard is one pod. It starts each node of a load as a pod of its own in the same namespace and removes it afterwards. `make deploy` checks the certificate of the cluster, so give it `K8S_CA_FILE`, or `K8S_TLS_VERIFY=false` for a test cluster. `deploy/helm/values.yaml` explains every value: ingress, storage, pod sizes, your own secret instead of the file. Its token (`K8S_TOKEN`) also creates the dashboard, so besides what the role of the chart gives it needs to create and change services and secrets and to see the namespace and its service account, which have to be there already. What is missing is named before anything is created.

If a pod is moved or deleted, its replacement goes on where it was. A load never takes more memory than its pod has. A smaller pod only makes it slower.

## Checks before anything starts

```bash
crossdock serve --check                 # everything the dashboard depends on
crossdock infradb preflight             # the state database and every stored connection
crossdock check connections             # also: stores, state, dbt, assistant
```

Each line says what works, and for what does not, which setting is wrong and what to do. Deployments run these checks first and stop if one fails. `PREFLIGHT_CONNECTIONS` decides whether one unreachable database stops a deployment (`require`) or is only reported (`warn`).
