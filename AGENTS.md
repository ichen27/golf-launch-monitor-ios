# SwingScope research

Use Python 3.13 and the virtual environment commands in README.md. Flight integration and input conventions belong in flight.py. Keep camera projection and estimation in camera.py and dataset screening and date holdouts in evaluate.py. Keep the browser chart numerically consistent with the integrator. The image-based pipeline lives under vision/. Preserve the separation between pixels, camera calibration and labels. Read docs/VISION.md before running training.

Run bash ci/run.sh before opening or updating a PR. Use topic branches, review the diff and wait for current checks and required reviews before any authorized merge. Never commit private data, calibrated models or credentials.

Do not infer player identity from sessions, selected club or handedness. Report synthetic tests separately from device validation. Include no-reads in coverage and keep source measurements separate from normalized outputs.
