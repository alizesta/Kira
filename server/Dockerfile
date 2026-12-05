FROM python:3.12-slim

ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PYTHONPATH=/app
WORKDIR /app

# Install only backend dependencies. The Windows desktop's Qt/UI dependencies
# are deliberately not part of the server image.
COPY server/requirements.txt /app/server/requirements.txt
RUN pip install --no-cache-dir -r /app/server/requirements.txt

COPY . /app
RUN addgroup --system kira && adduser --system --ingroup kira --home /app kira \
    && chown -R kira:kira /app

ENV KIRA_ENV=production
EXPOSE 8080
USER kira

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD ["python", "-c", "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8080/v1/health/ready', timeout=3)"]

CMD ["uvicorn", "server.kira_core.app:app", "--host", "0.0.0.0", "--port", "8080"]
