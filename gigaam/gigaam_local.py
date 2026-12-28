# /// script
# requires-python = ">=3.11,<3.13"
# dependencies = ["sherpa-onnx==2.0.4", "numpy", "fastapi", "uvicorn"]
# ///
import sys
import hashlib, shutil, tarfile, threading, urllib.request, tempfile
from pathlib import Path
import numpy as np
import sherpa_onnx
import uvicorn
from fastapi import Body, FastAPI, HTTPException
from fastapi.responses import PlainTextResponse

release = "sherpa-onnx-nemo-transducer-punct-giga-am-v4-ru-en-2026-11-28"
root = Path(__file__).resolve().parent / "models" / release
files = ["encoder.int8.onnx", "decoder.onnx", "joiner.onnx", "tokens.txt", "LICENSE"]
if not all((root / f).is_file() for f in files):
    root.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=root.parent) as tmp:
        archive = Path(tmp) / "model.tar.bz2"
        print("Downloading GigaAM V4 (167 MB)...", flush=True)
        url = f"https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/{release}.tar.bz2"
        with urllib.request.urlopen(url, timeout=90) as response, archive.open("wb") as out:
            shutil.copyfileobj(response, out)
        with archive.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != "e4221f872c942dd8b552df3c855eb7a7a01ab11893a0aceae7578bef2b5b2b23":
                raise ValueError("Invalid archive checksum")
        with tarfile.open(archive) as tar:
            for name in files:
                with tar.extractfile(f"{release}/{name}") as src, (Path(tmp)/name).open("wb") as dst:
                    shutil.copyfileobj(src, dst)
            for name in files:
                (Path(tmp)/name).replace(root/name)

model = sherpa_onnx.OfflineRecognizer.from_transducer(
    encoder=str(root/files[0]), decoder=str(root/files[1]),
    joiner=str(root/files[2]), tokens=str(root/files[3]),
    sample_rate=16000, model_type="nemo_transducer", feature_dim=64, num_threads=4, provider="cpu",
)
lock = threading.Lock()
app = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)

@app.get("/meetily/ready")
def ready():
    return PlainTextResponse("v4_rnnt")

@app.post("/meetily/pcm")
def pcm(data: bytes = Body(media_type="application/octet-stream")):
    if not data or len(data) % 2 or len(data) > 16000 * 2 * 120:
        raise HTTPException(400, "Expected up to 120 seconds of mono PCM16")
    samples = np.frombuffer(data, dtype="<i2").astype(np.float32) / 32768
    with lock:
        stream = model.create_stream()
        stream.accept_waveform(16000, samples)
        model.decode_stream(stream)
        return {"text": stream.result.text}

if __name__ == "__main__":
    server = uvicorn.Server(uvicorn.Config(app, host="127.0.0.1", port=8765, access_log=False))
    if "--parent" in sys.argv:
        import ctypes
        from ctypes import wintypes
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        kernel.OpenProcess.restype = wintypes.HANDLE
        kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
        kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        parent = kernel.OpenProcess(0x00100000, False, int(sys.argv[sys.argv.index("--parent") + 1]))
        if not parent:
            sys.exit("Meetily process no longer available")

        def watch_parent():
            try:
                kernel.WaitForSingleObject(parent, 0xFFFFFFFF)
                server.should_exit = True
            finally:
                kernel.CloseHandle(parent)

        threading.Thread(target=watch_parent, daemon=True).start()
    server.run()
