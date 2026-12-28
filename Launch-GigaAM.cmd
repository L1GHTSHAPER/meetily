@echo off
cd /d "%~dp0"
echo Starting Meetily and GigaAM V4. Keep this window open while recording.
uv run --python 3.11 "%~dp0gigaam\gigaam_local.py" --desktop
if errorlevel 1 pause
