# syntax=docker/dockerfile:1
# The release binary is a static musl executable with the frontend and the
# NetEase Cloud Music API embedded, so a scratch image is enough.
FROM scratch
WORKDIR /data
ENV NEOYPM_HOST=0.0.0.0 \
    NEOYPM_PORT=3000 \
    NEOYPM_DATA_DIR=/data
COPY target/x86_64-unknown-linux-musl/release/neoypm /neoypm
EXPOSE 3000
VOLUME ["/data"]
ENTRYPOINT ["/neoypm"]
