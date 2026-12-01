FROM ubuntu:22.04 AS build
# comment
RUN apt-get update && \
    apt-get install -y curl
ENV PATH="/opt/bin:$PATH"
COPY . /app
