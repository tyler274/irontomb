# CI tooling images

Images used by cache measurement are pinned by digest in `pins.json`.

- `ubuntu@sha256:b70dd3c4c01054b2d52f59986b17a9b070612a0a8eee1bc8a8dde885bd120e18` (`ubuntu:24.04` at pin time)
- `rust@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7` (`rust:1.99.1-slim` at pin time)

The Dockerfile starts from the rust digest and adds Python and Git. Rebuilds must keep the `FROM` digest; a floating tag is not a pin.
