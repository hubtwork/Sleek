<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/sleek-mark-dark.svg">
    <img src="docs/assets/sleek-mark-light.svg" alt="Sleek 가이드 레일 로고" width="88" height="88">
  </picture>
  <h1>Sleek</h1>
  <p><strong>일을 맡길 때마다 같은 설명을 반복하지 않아도 됩니다.</strong></p>
  <p><a href="README.md">English</a> · <strong>한국어</strong></p>
</div>

Sleek은 이미 쓰고 있는 코딩 에이전트에 공통 저장소 워크플로와 작업별 Git 워크트리를 제공합니다. 작업을 시작하는 방식을 한 번 정하고, Codex·Claude Code·Gemini CLI가 같은 프로젝트 지침을 참조하도록 연결하세요.

**[설치](#설치)** · **[작업 하나 열어보기](#작업-하나-열어보기)** · **[릴리스](https://github.com/hubtwork/Sleek/releases)** · **[기여](CONTRIBUTING.ko.md)**

## 설치

Homebrew를 쓰는 macOS 또는 Linux에서:

```sh
brew install hubtwork/tap/sleek
sleek --version
sleek setup --dry-run
```

미리보기에서 Sleek이 찾은 로컬 에이전트 프로필을 확인하세요. 하나만 연결하려면 `sleek setup --apply --agent codex`를 실행하세요. Claude Code나 Gemini CLI라면 `codex` 대신 `claude` 또는 `gemini`를 지정합니다. `--agent`를 생략하면 발견한 프로필을 모두 연결합니다. 프로필이 보이지 않으면 에이전트를 한 번 실행한 뒤 다시 미리 보고, 연결한 뒤에는 새 세션을 여세요.

Homebrew는 실행 파일만 설치합니다. 에이전트는 연결을 직접 적용할 때만 변경되며, Sleek이 관리하는 구간 밖의 텍스트와 에이전트의 설정·권한은 그대로 유지됩니다. 업그레이드 뒤에는 `sleek sync`로 이미 승인한 연결을 갱신할 수 있습니다. `sleek doctor`는 디스크에 있는 설정 상태만 보여줍니다. 별도 프로필 경로는 `--agent <id> --profile <absolute-directory>`로 지정하세요.

<details>
<summary>미리 빌드된 실행 파일과 소스 설치</summary>

[GitHub 릴리스](https://github.com/hubtwork/Sleek/releases)에서 운영체제와 아키텍처에 맞는 압축 파일을 고르세요. 압축을 풀기 전에 SHA-256 해시를 릴리스의 `SHA256SUMS`와 비교합니다. macOS에서는 `shasum -a 256 <archive>`, Linux에서는 `sha256sum <archive>`, PowerShell에서는 `Get-FileHash <archive> -Algorithm SHA256`을 사용합니다. `sleek`(Windows에서는 `sleek.exe`)을 `~/.sleek/bin`에 놓고 PATH에 추가하세요.

Rust와 Cargo를 설치했다면 Sleek 저장소를 체크아웃한 곳에서 소스로 설치할 수 있습니다.

```sh
cargo install --locked --path crates/sleek-cli --root "$HOME/.sleek"
export PATH="$HOME/.sleek/bin:$PATH"
```

Windows에서는 PowerShell에서 Cargo 명령을 실행하고, 위의 `export` 명령 대신 `$HOME\.sleek\bin`을 사용자 PATH에 추가하세요.

</details>

## 작업 하나 열어보기

**프로젝트 규칙을 공유합니다.** 신뢰하는 저장소의 루트에서 실행하세요.

```sh
sleek init all
```

`.sleek/workflow.md`를 수정한 뒤 팀에서 쓰는 지침 파일(`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`)과 함께 커밋하세요. 이미 있는 지침 파일은 덮어쓰지 않습니다. 필요하면 `sleek render claude` 등으로 형식을 미리 보고 참조를 직접 추가하세요.

**작업을 별도 워크트리에서 엽니다.** 예시의 기준 브랜치 이름은 실제 저장소에 맞춰 바꾸세요.

```sh
sleek project add demo --description "Demo app" --local "$PWD" --branch main
sleek workspace open demo fix-typo --json
```

반환된 `path`에서 수정하거나 테스트하고, 에이전트 세션도 그 경로에서 시작하세요. 원격 프로젝트는 작업을 열기 전에 기본 브랜치를 다시 찾아 최신 커밋을 가져옵니다. 갱신에 실패하면 오래된 커밋으로 몰래 열지 않습니다. Git은 필요하지만 워크트리에 GitHub CLI는 필요하지 않습니다.

**리뷰한 뒤 직접 정리합니다.** 변경을 프로젝트의 일반 PR 절차로 반영했으면 작업 폴더에서 나와 `sleek workspace close demo fix-typo --dry-run --json`으로 정리를 미리 확인하세요. 워크트리는 자동으로 삭제되지 않으며, 로컬 파일이나 작업 이력을 지키기 위해 정리를 거절할 수 있습니다. 특히 스쿼시 머지를 쓴다면 [작업 공간 보호와 복구](docs/workspaces.ko.md)를 참고하세요.

## 지금 할 수 있는 일

| 기능 | 하는 일 |
| --- | --- |
| [프로젝트 지침 공유](docs/architecture.ko.md) | Codex·Claude Code·Gemini CLI가 인식하는 지침 파일을 통해 공통 정책을 연결합니다. |
| [작업 공간 관리](docs/workspaces.ko.md) | 원본 체크아웃을 건드리지 않고 등록된 저장소에서 작업별 Git 워크트리를 엽니다. |
| [커밋 기준 조회](docs/project-inspection.ko.md) | 등록된 스냅샷에서 전체 파일이나 지정한 줄 범위를 읽고, 전체 트리나 지정한 파일 또는 디렉터리를 검색합니다. |
| [로컬 작업 기록](docs/observability.ko.md) | 관측 대상인 Sleek 작업의 결과를 로컬에 기록하고 `sleek dashboard`에서 보여줍니다. 에이전트 대화나 전체 명령 이력을 기록하지는 않습니다. |
| [로컬 지식 후보](crates/sleek-cli/skills/workspace/SKILL.md) | `sleek knowledge list`로 미승인 후보를 확인합니다. 분류 기준 파일이 이동하면 새 파일을 검토한 뒤 `sleek knowledge reframe`으로 원장 전체를 명시적으로 재분류합니다. |

Sleek은 모델을 직접 실행하거나 에이전트의 승인 절차를 우회하지 않습니다. 지침은 작업을 안내하지만, 에이전트가 실제로 읽고 따랐는지 증명하지는 않습니다. Git 워크트리는 프로세스 샌드박스가 아니며, 저장소 정책은 CI나 브랜치 보호를 대체하지 않습니다. 모델 공급자의 SDK나 API 키, 별도 서버는 필요하지 않습니다.

사용자 기본 지침은 `~/.sleek/workflow.md`에 있습니다. 기본 지침을 바꿔도 기존 프로젝트의 정책은 그대로입니다. 이미 제공하는 기능과 앞으로의 계획은 [아키텍처와 로드맵](docs/architecture.ko.md)에서 확인하세요.

**[기여 가이드](CONTRIBUTING.ko.md)** · **[보안 정책](SECURITY.ko.md)** · **[MIT 라이선스](LICENSE)**