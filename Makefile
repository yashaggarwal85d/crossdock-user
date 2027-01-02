# Targets:
#
#   make image      Bring the app, two files in this folder, to the machine that builds.
#   make build      Build your workflows/ and dbt/ into it.
#   make deploy     Bring it to where .env says, and start it there.
#   make rollback   The release before, on a server.
#
# One .env is one target. HOST in it is a server (over ssh) or localhost (this computer, with docker
# compose); with K8S_API_SERVER the target is that cluster. For several targets, have a folder with
# an .env for each.
#
# This is all there is to do from here. The deployed app does the rest itself: it starts loads and
# their pods, connects to the databases, tries every permission, and shows the logs.
#
# Three machines have a part in it. This one needs nothing but make: ssh, sftp and tar are a part of
# Windows, macOS and Linux. The one that builds (BUILD_HOST) needs docker. The one that runs the app
# (HOST) needs neither docker nor anything else. BUILD_HOST can be the same as HOST, and is if it is
# left out: then HOST needs docker after all. None needs the internet.
# Every setting comes from .env (see .env.example), the same file the app reads; it goes to the
# machines through ssh and never on a command line.

# Each line of a recipe is one that cmd.exe and sh understand alike: no variables of a shell, no
# single quotes, no scripts. What takes more than that is in deploy/ and runs on the other machine.
ifeq ($(OS),Windows_NT)
SHELL := cmd.exe
.SHELLFLAGS := /c
endif
# Without the files that macOS adds to an archive.
export COPYFILE_DISABLE := 1

# A line NAME=value of .env means the same to make. Only what is named here is used.
-include .env
quotes := ' "
setting = $(strip $(subst $(word 1,$(quotes)),,$(subst $(word 2,$(quotes)),,$($(1)))))

# Some shells set HOST to the name of this computer, which is not meant.
HOST       := $(if $(filter environment%,$(origin HOST)),,$(call setting,HOST))
DEPLOY_DIR := $(or $(call setting,DEPLOY_DIR),/opt/crossdock)
SSH_USER   := $(or $(call setting,SSH_USER),$(USER),$(USERNAME))
SSH_KEY    := $(call setting,SSH_KEY)
HUB_PORT   := $(or $(call setting,HUB_PORT),9096)
here       := localhost 127.0.0.1
# What HOST and K8S_API_SERVER say together.
TARGET     := $(if $(call setting,K8S_API_SERVER),cluster,$(if $(filter $(here),$(HOST)),computer,server))

# Where images are built, with docker: HOST if nothing else is said.
BUILD_HOST      := $(or $(call setting,BUILD_HOST),$(HOST))
BUILD_USER      := $(or $(call setting,BUILD_USER),$(SSH_USER))
BUILD_DIR       := $(or $(call setting,BUILD_DIR),crossdock_build)
# Kubernetes takes images from a registry. A server needs none.
DOCKER_REGISTRY := $(call setting,DOCKER_REGISTRY)
IMAGE_NAME      := $(or $(call setting,IMAGE_NAME),crossdock)
IMAGE           := $(if $(DOCKER_REGISTRY),$(DOCKER_REGISTRY)/)$(IMAGE_NAME)
# The one built last, or one of before.
IMAGE_TAG       ?= latest
# The app without your workflows, and the same with the compiler.
APP  := $(or $(call setting,CROSSDOCK_IMAGE),crossdock-app:latest)
APPS := $(APP) $(APP)-builder
# The app comes as two files, crossdock.tar.gz and crossdock-builder.tar.gz. One with both does too.
FILES := $(wildcard crossdock.tar crossdock.tar.gz crossdock-builder.tar crossdock-builder.tar.gz)

# Certificates that are files on this machine.
CA_CERT_FILE := $(call setting,CA_CERT_FILE)
K8S_CA_FILE  := $(call setting,K8S_CA_FILE)

# What the goal needs and .env does not have is asked in the terminal and added to it. .env is a
# file that this one includes, so make starts over then.
GOALS   := $(filter image build deploy rollback,$(MAKECMDGOALS))
NEEDED  := $(if $(GOALS),$(if $(filter cluster,$(TARGET)),$(if $(BUILD_HOST),,BUILD_HOST) K8S_TOKEN DOCKER_REGISTRY,$(if $(filter deploy rollback,$(GOALS)),HOST,$(if $(BUILD_HOST),,HOST))))
MISSING := $(sort $(foreach v,$(NEEDED),$(if $(call setting,$(v)),,$(v))))
ifneq ($(MISSING),)
ifeq ($(OS),Windows_NT)
$(error Set these in .env, .env.example explains them: $(MISSING))
endif
.PHONY: ask
.env: ask
ask:
	@sh deploy/setup.sh $(MISSING)
# Only reached when nobody could be asked.
$(GOALS): unanswered
.PHONY: unanswered
unanswered:
	@echo "ERROR: set these in .env: $(MISSING)"; exit 1
endif

# With a key named, ssh would no longer try the usual ones by itself.
HOME_DIR := $(or $(HOME),$(subst \,/,$(USERPROFILE)))
SSH_KEYS := $(if $(SSH_KEY),$(patsubst %,-i %,$(SSH_KEY) $(wildcard $(HOME_DIR)/.ssh/id_ed25519 $(HOME_DIR)/.ssh/id_ecdsa $(HOME_DIR)/.ssh/id_rsa)))
# A line that says nothing for a while is cut off by many networks, so ssh asks now and then.
SSH_WITH := $(SSH_KEYS) -o StrictHostKeyChecking=accept-new -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=15 -o ServerAliveCountMax=4
SSH      := ssh $(SSH_WITH)
BUILDER  := $(if $(filter $(here),$(BUILD_HOST)),sh -c,$(SSH) $(BUILD_USER)@$(BUILD_HOST))
SERVER   := $(SSH) $(SSH_USER)@$(HOST)

# Puts files of this folder into a new folder on another machine: $(call SEND,machine,folder,files)
SEND = tar -cf - $(3) $(wildcard .env) | $(1) "umask 077 && rm -rf $(2) && mkdir -p $(2) && cd $(2) && tar -xmf -"
# A certificate too, if there is one: $(call SEND_FILE,machine,folder/name,file)
SEND_FILE = $(if $(3),$(1) "cat > $(2)" < "$(3)")
# A large file to the machine that builds. If the line breaks, sftp goes on where it was, now and
# at the next call of make. Without sftp there it goes in one piece. What arrived is looked at.
SFTP      = echo reput "$(1)" "$(BUILD_DIR)/files/$(1)" | sftp $(SSH_WITH) -o ConnectionAttempts=10 $(if $(filter %.tar,$(1)),-C) -b - $(BUILD_USER)@$(BUILD_HOST)
SEND_ALL  = ($(call SFTP,$(1)) || $(call SFTP,$(1)) || $(call SFTP,$(1)) || $(call SFTP,$(1)) || $(BUILDER) "cd $(BUILD_DIR)/files && cat > $(1).whole && mv $(1).whole $(1)" < "$(1)") && $(BUILDER) "cd $(BUILD_DIR)/image && bash deploy/load.sh is_whole $(1)"
SEND_BIG  = ($(call SEND_ALL,$(1))) || (echo ---- $(1) did not arrive whole, so once more && $(call SEND_ALL,$(1)))

# Plain `make` only says what there is.
.DEFAULT_GOAL := help
.PHONY: help image build deploy rollback
help:
	$(info make image      bring the app, two files in this folder, to the machine that builds)
	$(info make build      build your workflows/ and dbt/ into it)
	$(info make deploy     bring it to where .env says: a server, this computer or Kubernetes)
	$(info make rollback   the release before, on a server)
	$(info )
	$(info $(if $(HOST)$(filter cluster,$(TARGET)),.env says: $(if $(filter cluster,$(TARGET)),Kubernetes at $(call setting,K8S_API_SERVER),$(if $(filter computer,$(TARGET)),this computer,the server $(HOST))),.env does not say where to yet: set HOST))
	@cd .

# The files are brought to the machine that builds, and the images in them get the name of APP there,
# whatever they were called. With CROSSDOCK_IMAGE and no files, they come from that registry.
.PHONY: files-can-come $(addprefix load-,$(FILES))
files-can-come:
	@$(call SEND,$(BUILDER),$(BUILD_DIR)/image,deploy)
	@$(BUILDER) "umask 077 && mkdir -p $(BUILD_DIR)/files && cd $(BUILD_DIR)/files && touch $(FILES)"
ifneq ($(filter $(here),$(BUILD_HOST)),)
# No script, because this computer may be Windows: make itself reads what docker says.
name_of = $(APP)$(if $(filter %-builder,$(1)),-builder)
rename  = $(if $(filter-out $(call name_of,$(1)),$(1)),docker tag $(1) $(call name_of,$(1)) && docker rmi $(1) && )
$(addprefix load-,$(FILES)): load-%:
	$(info ---- $* is here. Docker takes it in, which can take some minutes)
	$(eval loaded := $(filter-out Loaded image:,$(shell docker load -q -i "$*")))
	$(if $(loaded),,$(error docker does not take $*))
	@$(foreach name,$(loaded),$(call rename,$(name)))echo ---- Docker has $(foreach name,$(loaded),$(call name_of,$(name)))
else
$(addprefix load-,$(FILES)): load-%: files-can-come
	@echo ---- $* is brought to $(BUILD_HOST). This can take some minutes
	@$(call SEND_BIG,$*)
	@$(BUILDER) "cd $(BUILD_DIR)/image && bash deploy/load.sh load $*"
endif
ifneq ($(FILES),)
image: $(addprefix load-,$(FILES))
else ifeq ($(call setting,CROSSDOCK_IMAGE),)
image:
	@echo ERROR: the app is not here. Put its two files crossdock.tar.gz and crossdock-builder.tar.gz into this folder and try again: docs/install.md && exit 1
else ifneq ($(filter $(here),$(BUILD_HOST)),)
image:
	docker pull $(APP)
	docker pull $(APP)-builder
else
# What this machine gets for the other lies here as a file until it has arrived.
REMOVE := $(if $(filter Windows_NT,$(OS)),del,rm -f)
image:
	@$(call SEND,$(BUILDER),$(BUILD_DIR)/image,deploy)
	@$(BUILDER) "cd $(BUILD_DIR)/image && bash deploy/image.sh" || (((echo ---- That machine does not reach the registry, so this one tries && docker pull --platform linux/amd64 $(APP) && docker pull --platform linux/amd64 $(APP)-builder && docker save -o crossdock.tar $(APPS)) || (echo ---- ERROR: neither that machine nor this one gets $(APP). Put the files crossdock.tar.gz and crossdock-builder.tar.gz into this folder and try again: docs/install.md && exit 1)) && $(MAKE) --no-print-directory image && $(REMOVE) crossdock.tar)
endif

# Compose calls what it builds by this name, and starts that.
ifeq ($(TARGET),computer)
export RUN_IMAGE := $(IMAGE):$(IMAGE_TAG)
export CROSSDOCK_IMAGE := $(APP)
endif

build:
ifeq ($(TARGET),computer)
	docker compose build
else
	@$(call SEND,$(BUILDER),$(BUILD_DIR)/new,deploy $(wildcard workflows) $(wildcard dbt))
	@$(BUILDER) "cd $(BUILD_DIR)/new && bash deploy/build.sh $(IMAGE)"
endif

# A dashboard that looks after other servers too (HUB_HOSTS) reaches them as make does.
HUB_FLAGS := --data-dir $(DEPLOY_DIR)/hub_data $(if $(call setting,HUB_HOSTS),--ssh-user $(or $(call setting,HUB_SSH_USER),$(SSH_USER)) --remote-dir $(or $(call setting,HUB_REMOTE_DIR),$(DEPLOY_DIR)))
# With `-` only the program is installed, because the dashboard of another server starts its loads.
HUB       := $(if $(filter false,$(call setting,DASHBOARD)),-,$(HUB_PORT) $(HUB_FLAGS))

deploy: deploy-to-$(TARGET)
.PHONY: deploy-to-server deploy-to-computer deploy-to-cluster

# The program and dbt are taken out of the image where it is, and go to the server through this
# machine if that is another one. Loads that are running keep their old program.
TAKE_OUT := bash deploy/release.sh $(IMAGE):$(IMAGE_TAG)
deploy-to-server:
	@$(call SEND,$(SERVER),$(DEPLOY_DIR)/incoming,deploy $(wildcard dbt))
	@$(call SEND_FILE,$(SERVER),$(DEPLOY_DIR)/incoming/ca.pem,$(CA_CERT_FILE))
	@$(if $(filter $(HOST),$(BUILD_HOST)),,$(call SEND,$(BUILDER),$(BUILD_DIR)/release,deploy))
	@$(if $(filter $(HOST),$(BUILD_HOST)),$(SERVER) "cd $(DEPLOY_DIR)/incoming && mkdir release && $(TAKE_OUT) | tar -xzf - -C release",$(BUILDER) "cd $(BUILD_DIR)/release && $(TAKE_OUT); rm -f .env" | $(SERVER) "cd $(DEPLOY_DIR)/incoming && mkdir release && tar -xzf - -C release")
	@$(SERVER) "cd $(DEPLOY_DIR) && bash incoming/deploy/vm-activate.sh $(HUB)"

deploy-to-computer:
	docker compose up -d --wait
	@echo ---- The dashboard is at http://localhost:$(HUB_PORT)/ui

# The build machine asks the cluster, with the tools of the image.
deploy-to-cluster:
	@$(call SEND,$(BUILDER),$(BUILD_DIR)/k8s,deploy)
	@$(call SEND_FILE,$(BUILDER),$(BUILD_DIR)/k8s/ca.pem,$(CA_CERT_FILE))
	@$(call SEND_FILE,$(BUILDER),$(BUILD_DIR)/k8s/k8s-ca.pem,$(K8S_CA_FILE))
	@$(BUILDER) "cd $(BUILD_DIR)/k8s && bash deploy/k8s.sh $(IMAGE):$(IMAGE_TAG)"

# Or a certain one: ROLLBACK_TAG=<tag>, one of releases/ on the server.
rollback:
	$(if $(filter server,$(TARGET)),,$(error Only a server keeps releases. For Kubernetes deploy a build of before: make deploy IMAGE_TAG=<tag>))
	@$(SERVER) "cd $(DEPLOY_DIR) && bash deploy/vm-activate.sh --rollback $(or $(ROLLBACK_TAG),previous) $(HUB)"
