# The app with the workflows of this folder in it. Run by `make build` (deploy/build.sh).
# IMAGE is the app itself. The image `<IMAGE>-builder` holds the compiler and the compiled parts
# of the app, so nothing is downloaded while this is built.
ARG IMAGE=crossdock-app:latest
FROM ${IMAGE}-builder AS build
COPY workflows /workflows
RUN crossdock-build /workflows /crossdock

FROM ${IMAGE}
COPY --from=build /crossdock /usr/local/bin/crossdock
# dbt/ builds the silver and gold tables, if there is one.
COPY db[t] /opt/dbt
