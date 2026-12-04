FROM gcr.io/distroless/static:nonroot
ARG TARGETARCH
COPY --chmod=0755 ${TARGETARCH}/oxyaml /usr/local/bin/oxyaml
WORKDIR /work
USER 65532:65532
ENTRYPOINT ["oxyaml"]
CMD ["check", "."]
