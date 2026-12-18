# Fedora Copr build entrypoint (SCM -> make_srpm).
# Runs with network access before mock builds the RPM offline.

NAME    := authface
SPEC    ?= packaging/authface.spec
VERSION := $(shell awk '/^Version:/ {print $$2; exit}' $(SPEC))
outdir  ?= $(PWD)

MODEL_URL         := https://github.com/deepinsight/insightface/releases/download/v0.7/buffalo_sc.zip
MODEL_CHECKSUM    := 9cc6e4a75f0e2bf0b1aed94578f144d15175f357bdc05e815e5c4a02b319eb4f
DETECTOR_URL      := https://raw.githubusercontent.com/Linzaer/Ultra-Light-Fast-Generic-Face-Detector-1MB/0f9ca4a9fc80170fd505168fd1132b837141f7df/models/onnx/version-slim-320.onnx
DETECTOR_CHECKSUM := e9adbd0f920ddcce9368434c4d34d72520dc0c19b526fd44b4ef49bde2c3b1a8

.PHONY: srpm

srpm:
	set -euo pipefail; \
	WORK=$$(mktemp -d); \
	trap 'rm -rf "$$WORK"' EXIT; \
	SRC_DIR="$$WORK/sources"; \
	mkdir -p "$$SRC_DIR" "$(outdir)"; \
	if command -v dnf >/dev/null 2>&1; then \
		for tool in cargo curl unzip rpmbuild; do \
			if ! command -v $$tool >/dev/null 2>&1; then \
				dnf -y install cargo rust curl unzip rpm-build; \
				break; \
			fi; \
		done; \
	fi; \
	echo "==> Creating source tarball $(NAME)-$(VERSION).tar.gz"; \
	tar --exclude='.git' \
	    --exclude='./target' \
	    --exclude='./vendor' \
	    --exclude='./.cargo' \
	    --exclude='./models' \
	    --exclude='./rpmbuild' \
	    --exclude='*.rpm' \
	    --exclude='*.tar.gz' \
	    --exclude='*.tar.xz' \
	    --transform='s,^\.,$(NAME)-$(VERSION),' \
	    -czf "$$SRC_DIR/$(NAME)-$(VERSION).tar.gz" .; \
	echo "==> Vendoring Cargo crates (offline Copr build)"; \
	cargo vendor --locked --versioned-dirs "$$WORK/vendor" >/dev/null; \
	tar -C "$$WORK" -cJf "$$SRC_DIR/$(NAME)-$(VERSION)-vendor.tar.xz" vendor; \
	echo "==> Fetching and verifying ONNX models"; \
	if [ -f "models/w600k_mbf.onnx" ]; then \
		cp "models/w600k_mbf.onnx" "$$SRC_DIR/w600k_mbf.onnx"; \
	else \
		curl -fsSL --retry 5 --retry-delay 2 --retry-all-errors \
		     --connect-timeout 20 -o "$$WORK/buffalo_sc.zip" "$(MODEL_URL)"; \
		unzip -oqj "$$WORK/buffalo_sc.zip" "w600k_mbf.onnx" -d "$$SRC_DIR/"; \
	fi; \
	echo "$(MODEL_CHECKSUM)  $$SRC_DIR/w600k_mbf.onnx" | sha256sum -c -; \
	if [ -f "models/version-slim-320.onnx" ]; then \
		cp "models/version-slim-320.onnx" "$$SRC_DIR/version-slim-320.onnx"; \
	else \
		curl -fsSL --retry 5 --retry-delay 2 --retry-all-errors \
		     --connect-timeout 20 -o "$$SRC_DIR/version-slim-320.onnx" "$(DETECTOR_URL)"; \
	fi; \
	echo "$(DETECTOR_CHECKSUM)  $$SRC_DIR/version-slim-320.onnx" | sha256sum -c -; \
	cp packaging/authface.tmpfiles "$$SRC_DIR/authface.tmpfiles"; \
	echo "==> Building SRPM into $(outdir)"; \
	rpmbuild -bs \
	    --define "_sourcedir $$SRC_DIR" \
	    --define "_srcrpmdir $(outdir)" \
	    "$(SPEC)"
