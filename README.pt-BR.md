# mini-iac

[![CI](https://img.shields.io/github/actions/workflow/status/seu-usuario/mini-iac/ci.yml?branch=main&label=CI)](https://github.com/seu-usuario/mini-iac/actions)
[![Rust](https://img.shields.io/badge/rust-1.75%2B-orange.svg?logo=rust)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

> **Idioma / Language:** [English](README.md) | [Português (Brasil)](README.pt-BR.md)

**CLI declarativa em Rust para provisionamento de ambientes Linux e auditoria de *configuration drift*.**

O `mini-iac` lê um manifesto YAML declarativo que descreve o estado desejado de um host Linux — pacotes do sistema, arquivos gerenciados (verificados por hash SHA-256 e permissões octais), links simbólicos (*symlinks*) e serviços `systemd` — inspeciona o estado atual da máquina, calcula um plano de diferenças e converge o ambiente de forma idempotente.

---

## Funcionalidades

* **Manifestos YAML Declarativos (`v1.0`)**: Defina pacotes, arquivos, symlinks e unidades `systemd` em um único arquivo versionado com resolução automática de caminhos relativos.
* **Detecção de *Drift* e Auditoria de Conformidade**: Compare o estado real do host com o manifesto usando digests SHA-256, verificação de permissões octais (`0644`, `0755`), alvos de symlinks e estados de serviços (`active` / `enabled`).
* **Motor de Execução Idempotente**: Aplica apenas as alterações necessárias (`Create`, `Update`, `Delete`), ignorando recursos já convergentes (`NoOp`).
* **Controles de Segurança**: Suporte a `--dry-run`, confirmação interativa (`[y/N]`), `-y` / `--auto-approve` para automação e backups automáticos `.bak` via `--backup`.
* **Pronto para CI/CD**: Saída nativa em `--json` em todos os subcomandos e códigos de saída semânticos (`0`, `1`, `2`).

---

## Arquitetura

![Diagrama de Arquitetura](./arquitetura.jpeg)  

1. **Parser e Validador de Manifesto (`src/manifest.rs`)**: Faz o parsing do YAML, valida a versão do schema (`"1.0"`), verifica permissões octais, confirma a existência de arquivos de origem quando `state: present` e impede recursos duplicados ou colisões de caminho.
2. **Inspetor de Sistema (`src/inspector.rs`)**: Consulta o sistema de arquivos do host, calcula hashes SHA-256, inspeciona alvos de symlinks, verifica pacotes instalados e consulta estados de serviços `systemd`.
3. **Motor de Diff (`src/engine/diff.rs`)**: Gera um `ExecutionPlan` categorizando mudanças em `Create`, `Update`, `Delete` e `NoOp`, exibindo diffs coloridos legíveis ou JSON estruturado.
4. **Motor de Execução (`src/engine/executor.rs`)**: Executa alterações no sistema de forma segura com preservação opcional de backups `.bak` e simulação *dry-run*.

---

## Instalação

### Compilação a partir do Código-Fonte

Requer Rust (`1.75+`) e Cargo:

```bash
git clone https://github.com/seu-usuario/mini-iac.git
cd mini-iac
cargo build --release
sudo cp target/release/mini-iac /usr/local/bin/
```

### Build via Docker (Debian Bookworm)

```bash
docker build -f Dockerfile.dev --target test-target -t mini-iac:latest .
docker run --rm mini-iac:latest --help
```

---

## Uso

```bash
# 1. Validar sintaxe e regras semânticas do manifesto
mini-iac -f examples/manifest.yaml validate

# 2. Visualizar plano de execução sem modificar o sistema
mini-iac -f examples/manifest.yaml plan

# 3. Aplicar alterações interativamente (com backup automático .bak)
mini-iac -f examples/manifest.yaml apply --backup

# 4. Aplicação não-interativa para pipelines CI/CD ou scripts
mini-iac -f examples/manifest.yaml apply -y

# 5. Auditar conformidade do sistema (retorna exit code 1 se houver drift)
mini-iac -f examples/manifest.yaml audit --strict

# 6. Gerar saída JSON estruturada para integração com outras ferramentas
mini-iac -f examples/manifest.yaml --json plan
```

### Códigos de Saída Semânticos (*Exit Codes*)

| Código | Significado |
| :--- | :--- |
| `0` | Sucesso / Sistema em conformidade com o manifesto (sem *drift*). |
| `1` | Falha de inspeção ou execução, ou *drift* detectado em `audit --strict`. |
| `2` | Erro de leitura do arquivo, sintaxe YAML inválida ou falha de validação semântica. |

---

## Exemplo de Manifesto

```yaml
version: "1.0"
metadata:
  name: baseline-server
  description: Pacotes base, arquivos de configuração, symlinks e serviços

resources:
  packages:
    - name: curl
      state: present
    - name: telnet
      state: absent

  files:
    - path: /etc/myapp/config.toml
      source: ./configs/config.toml
      mode: "0644"
      state: present

  symlinks:
    - path: /usr/local/bin/myapp
      target: /opt/myapp/bin/myapp
      state: present

  services:
    - name: ssh
      active: true
      enabled: true
```

---

## Desenvolvimento e Testes

```bash
# Verificar formatação do código
cargo fmt --check

# Executar linter com avisos tratados como erro
cargo clippy --all-targets -- -D warnings

# Executar suíte de testes unitários
cargo test

# Executar testes End-to-End (E2E) isolados em container
chmod +x tests/e2e_container.sh
./tests/e2e_container.sh
```

---

## Licença

Este projeto está licenciado sob a licença MIT. Consulte o arquivo [LICENSE](LICENSE) para mais detalhes.