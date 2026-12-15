#!/usr/bin/env bash
set -euo pipefail

export MSYS_NO_PATHCONV=1

IMAGE_NAME="mini-iac:e2e-test"

# Detecta automaticamente o primeiro arquivo .yaml ou .yml dentro de examples/
LOCAL_MANIFEST=$(find examples -maxdepth 1 -type f \( -name "*.yaml" -o -name "*.yml" \) | head -n 1)

if [ -z "$LOCAL_MANIFEST" ]; then
  echo "ERRO: Nenhum arquivo .yaml ou .yml encontrado na pasta examples/"
  exit 1
fi

MANIFEST_PATH="/workspace/$LOCAL_MANIFEST"
echo ">>> Usando manifesto detectado: $MANIFEST_PATH"

echo "=== [1/4] Construindo imagem multi-stage (test-target) ==="
docker build -f Dockerfile.dev --target test-target -t "$IMAGE_NAME" .

echo "=== [2/4] Validando manifesto e verificando drift inicial ==="
docker run --rm "$IMAGE_NAME" -f "$MANIFEST_PATH" validate
set +e
docker run --rm "$IMAGE_NAME" -f "$MANIFEST_PATH" audit --strict
AUDIT_EXIT=$?
set -e
if [ "$AUDIT_EXIT" -ne 1 ]; then
  echo "FALHA: Esperado exit code 1 no audit inicial com drift, obtido: $AUDIT_EXIT"
  exit 1
fi

echo "=== [3/4] Executando ciclo completo (plan -> apply -y -> audit --strict) ==="
docker run --rm --entrypoint bash "$IMAGE_NAME" -c "
  set -e
  echo '--> Gerando plano (JSON)...'
  mini-iac -f $MANIFEST_PATH --json plan > /tmp/plan.json
  grep -q '\"changes\"' /tmp/plan.json

  echo '--> Aplicando manifesto com auto-approve...'
  mini-iac -f $MANIFEST_PATH apply -y

  echo '--> Auditando conformidade após apply (exit code esperado: 0)...'
  mini-iac -f $MANIFEST_PATH audit --strict

  echo '--> Testando idempotência...'
  mini-iac -f $MANIFEST_PATH --json apply -y | grep -q '\"no_changes\"'
"

echo "=== [4/4] Removendo imagem temporária ==="
docker rmi "$IMAGE_NAME" >/dev/null

echo "✔ Todos os testes E2E passaram com sucesso!"