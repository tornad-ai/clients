"""Local CLI demonstration. Uses temporary homes, random test data and no public source."""
import hashlib
import json
import os
from pathlib import Path
import signal
import sys
import subprocess
from tempfile import TemporaryDirectory

TORNAD = (Path(sys.argv[1]).resolve() if len(sys.argv) > 1
          else Path(__file__).resolve().with_name("tornad"))


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.digest()


def run():
    with TemporaryDirectory(prefix="tornad-demo-") as directory:
        root = Path(directory)
        model = root / "models" / "tiny"
        model.mkdir(parents=True)
        weights = model / "test.safetensors"
        # Synthetic transport test only. The file is never executed or loaded.
        with weights.open("wb") as stream:
            size = 256 * 1024 * 1024
            header = json.dumps({"test":{"dtype":"U8","shape":[size],"data_offsets":[0,size]}}).encode()
            header += b" " * (-len(header) % 8)
            stream.write(len(header).to_bytes(8, "little"))
            stream.write(header)
            for _ in range(256):
                stream.write(os.urandom(1024 * 1024))

        def cmd(home, *args):
            return [str(TORNAD), "--local-only", "--json", "--home", str(root / home), *args]

        def execute(home, *args):
            result = subprocess.run(cmd(home, *args), cwd=root, capture_output=True,
                                    text=True, timeout=60)
            if result.returncode:
                raise RuntimeError(result.stderr[-600:])
            return json.loads(result.stdout)["data"]

        key = execute("publisher", "source", "keygen", "--out", "demo.key")["public_key"]
        for home in ("publisher", "reader"):
            execute(home, "source", "disable", "tornad")
        publisher = subprocess.Popen(
            cmd("publisher", "source", "publish", "studio", "--directory", "models",
                "--key-file", "demo.key", "--license", "MIT", "--serve"),
            cwd=root, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            line = ""
            for line in publisher.stderr:
                event = json.loads(line).get("event", {})
                if event.get("type") == "serving":
                    address = event["address"]
                    break
            else:
                raise RuntimeError("The publisher did not start: " + line[:500])
            print("Local publisher ready. Default source disabled on both nodes.")
            execute("reader", "source", "add", "studio", key)
            data = root / "publisher" / "data"
            snapshot = next((data / "catalogs").glob("*.sqlite"))
            packet = data / "sources" / (key + ".packet")
            execute("reader", "--source", "studio", "sync", "--catalog", str(snapshot),
                    "--packet", str(packet))
            hits = execute("reader", "--source", "studio", "search", "tiny")
            if not hits or hits[0]["entry"]["manifest"]["name"] != "studio/tiny":
                raise RuntimeError("The expected entry was missing from the catalog")
            print("Signed catalog verified. Downloading 256 MiB over local iroh.")
            args = ("--source", "studio", "get", "studio/tiny", "--from", address)
            reader = subprocess.Popen(cmd("reader", *args), cwd=root, text=True,
                                      stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            try:
                for line in reader.stderr:
                    event = json.loads(line).get("event", {})
                    if event.get("type") == "progress" and event["bytes"] >= 96 * 1024 * 1024:
                        reader.send_signal(signal.SIGINT)
                        print("Transfer interrupted at", event["bytes"], "bytes.")
                        break
                else:
                    raise RuntimeError("Expected a progress event: " + line[:500])
                reader.communicate(timeout=10)
                if reader.returncode == 0:
                    raise RuntimeError("The transfer finished before interruption")
            finally:
                if reader.poll() is None:
                    reader.kill()
                    reader.wait()
            if execute("reader", "list"):
                raise RuntimeError("The partial model was installed")
            if execute("reader", "seed", "--status")["state"] != "stopped":
                raise RuntimeError("The failed transfer started a worker")
            retry = subprocess.run(cmd("reader", *args), cwd=root, text=True, capture_output=True, timeout=90)
            if retry.returncode:
                raise RuntimeError(retry.stderr[-600:])
            first = next((e["bytes"] for e in (json.loads(l).get("event", {}) for l in retry.stderr.splitlines())
                          if e.get("type") == "progress"), None)
            print("First progress after retry:", first, "bytes.")
            if first is None or first < 64 * 1024 * 1024:
                raise RuntimeError("Expected at least 64 MiB retained after SIGINT")
            installed = json.loads(retry.stdout)["data"]
            if installed["id"] != hits[0]["id"]:
                raise RuntimeError("The downloaded content id differs from the signed id")
            if sha256(weights) != sha256(Path(installed["path"]) / weights.name):
                raise RuntimeError("The verified installation differs from its source")
            if execute("reader", "seed", "--status")["state"] not in ("starting", "sharing"):
                raise RuntimeError("Automatic sharing did not start after resume")
            print("OK. The installed bytes match the original file and sharing started.")
        finally:
            if publisher.poll() is None:
                publisher.send_signal(signal.SIGINT)
                try:
                    publisher.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    publisher.kill()
                    publisher.wait()
            execute("reader", "seed", "--stop")


if __name__ == "__main__":
    run()
