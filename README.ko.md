# Sleek

[English](README.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/sleek-mark-dark.svg">
  <img src="docs/assets/sleek-mark-light.svg" alt="Sleek 가이드 레일 로고" width="84" height="84">
</picture>

하나의 저장소 워크플로우를 여러 코딩 에이전트에서 기본 지침 형식으로 사용합니다.

Sleek은 Codex, Claude Code, Gemini CLI에 공통 프로젝트 지침을 연결하는 Rust CLI입니다.
각 에이전트가 인식하는 지침 파일을 만들고, 모두 같은 정책을 참조하도록 합니다.
에이전트를 직접 실행하지 않으며, 공급자 SDK나 API 키, 별도 서버도 필요하지 않습니다.

## 설치

Sleek의 기본 홈 디렉터리는 `~/.sleek`입니다. Homebrew는 자체 설치 경로에서 실행 파일을
관리하고 PATH에 연결합니다. Sleek 홈은 `sleek setup` 또는 `sleek init`을 처음 실행할
때 초기화됩니다. 독립 설치에서는 실행 파일을 `~/.sleek/bin`에 둡니다.

### Homebrew (macOS와 Linux)

최신 공개 릴리스를 설치한 뒤, 어느 로컬 에이전트 프로필이 바뀌는지 먼저 확인합니다.

```sh
brew install hubtwork/tap/sleek
sleek setup --dry-run
```

예상한 프로필이 나오면 `sleek setup --apply`를 실행합니다. 프로필이 하나도 없다면
에이전트를 한 번 시작한 뒤 미리보기 명령을 다시 실행합니다.

Homebrew는 실행 파일만 관리합니다. 에이전트 연결은 사용자 세션에서 직접 실행해야 합니다.
연결 계획을 적용하더라도 에이전트 설정이나 권한은 바뀌지 않습니다.

### 미리 빌드된 실행 파일

[GitHub 릴리스](https://github.com/hubtwork/Sleek/releases)에서 운영체제와 아키텍처에 맞는
압축 파일을 내려받습니다. 파일의 SHA-256 해시값을 릴리스의 `SHA256SUMS`에 기록된 값과
비교합니다. 예를 들어 macOS에서는 `shasum -a 256 <archive>`, Linux에서는
`sha256sum <archive>`, PowerShell에서는 `Get-FileHash <archive> -Algorithm SHA256`을
사용할 수 있습니다. 압축 파일에는 실행 파일과 `LICENSE`가 들어 있습니다. 압축을 풀고
`sleek`(Windows에서는 `sleek.exe`)을 `~/.sleek/bin`에 놓은 다음 해당 디렉터리를
PATH에 추가합니다.

### 소스에서 설치

macOS 또는 Linux에 Rust와 Cargo를 설치한 뒤, Sleek 저장소를 체크아웃한 경로에서 다음
명령을 실행합니다.

```sh
cargo install --locked --path crates/sleek-cli --root "$HOME/.sleek"
export PATH="$HOME/.sleek/bin:$PATH"
sleek setup
sleek --version
```

쉘을 다시 열었을 때도 PATH 설정을 유지하려면 쉘 설정 파일에 PATH 설정 줄을 추가합니다.
Windows에서는 PowerShell에서
`cargo install --locked --path crates/sleek-cli --root "$HOME/.sleek"`을 실행한 뒤
사용자 PATH에 `$HOME\.sleek\bin`을 추가합니다.

## 로컬 에이전트 연결

```sh
sleek setup --dry-run                    # 파일을 변경하지 않고 에이전트 경로 확인
sleek setup --apply                      # 발견된 로컬 프로필을 모두 연결
sleek setup --apply --agent claude       # 한 에이전트만 연결
sleek doctor                             # 디스크 상태 확인, 에이전트 로그인 불필요
sleek sync                               # 이전에 승인한 연결 갱신
```

별도의 에이전트 설정 디렉터리를 알고 있다면
`--agent <id> --profile <absolute-directory>`를 사용합니다. 경로를 지정하지 않으면
에이전트의 기본 홈과 공식 문서에 나오는 환경 변수 설정을 따릅니다. 프로필 디렉터리가
아직 없다면 에이전트를 한 번 실행해 주세요. Sleek은 사용자가 지정한 Gemini 컨텍스트
파일명을 추측하거나 에이전트 프로필 디렉터리를 만들지 않습니다.

전역 지침 파일은 `~/.sleek/workflow.md`를 참조합니다. Sleek이 관리하는 구간 밖의 기존
내용은 그대로 유지됩니다. `brew upgrade` 직후 변경 사항을 확인하려면 `sleek sync`를
실행합니다. 일반 `setup` 또는 `init`도 이전에 승인한 연결을 확인하지만, 새 프로필은
자동으로 연결하지 않습니다. 관리 구간이 달라졌다는 경고가 나오면 원인을 확인한 뒤 갱신해
주세요. 에이전트가 지침을 다시 읽을 수 있도록 세션을 재시작합니다. `doctor`는 에이전트가
지침을 실제로 읽거나 따랐는지는 확인하지 않습니다.

## 프로젝트 설정

대상 프로젝트의 루트에서 다음 명령을 실행합니다.

```sh
sleek init all
# 또는 하나만 선택: sleek init codex / sleek init claude / sleek init gemini

# 파일을 변경하지 않고 지침 파일의 초안만 확인:
sleek render claude
```

Sleek은 재사용할 수 있는 초기 지침으로 `~/.sleek/workflow.md`를 만듭니다. 앞으로 새로
설정하는 프로젝트에 적용할 기본값은 이 파일에서 수정하고, 다른 홈을 사용하려면
`SLEEK_HOME`에 절대 경로를 지정합니다. `sleek init`은 프로젝트 정책이 없는 경우에만
초기 지침을 복사합니다. 특정 프로젝트의 규칙을 바꾸려면 그 프로젝트의
`.sleek/workflow.md`를 수정합니다.

Codex는 `AGENTS.md`의 참조 지침을 읽고, Claude Code와 Gemini CLI는 각각
`CLAUDE.md`와 `GEMINI.md`에서 정책을 가져옵니다. 해당 지침 파일이 이미 있으면 Sleek은
내용을 그대로 둡니다. 필요하면 `sleek render <agent>`로 미리 보고 참조 구문을 직접
추가합니다. 프로젝트 정책과 사용할 지침 파일을 커밋한 뒤 새 에이전트 세션을 시작합니다.
사용자 홈은 저장소 정책을 대체하지 않습니다.

하위 디렉터리에서 세션을 시작하면 호스트가 시작 경로 밖의 저장소 정책을
불러올 때 승인을 요구할 수 있습니다(예: Claude Code의 외부 경로 import).
정책을 읽지 못한 경우 Git 루트에서 다시 시작하거나 에이전트에서 직접
승인하세요. Sleek은 그 승인 절차를 우회하지 않습니다.

## 아키텍처

- `sleek-core`: 공통 워크플로우와 어댑터 인터페이스
- `sleek-adapters`: 에이전트별 지침 파일 생성
- `sleek`: CLI 명령과 파일시스템 작업

자세한 내용은 [아키텍처와 로드맵](docs/architecture.ko.md)을 참고하세요. 정책은 지침을
제공하며, 샌드박스나 CI 검사를 대체하지 않습니다.

## 기여

PR을 열기 전에 [기여 가이드](CONTRIBUTING.ko.md)를 확인해 주세요. 보안 문제는
[보안 정책](SECURITY.ko.md)에 따라 비공개로 제보해 주세요.

## 라이선스

Sleek은 [MIT 라이선스](LICENSE)로 배포됩니다. `LICENSE`에 있는 영어 원문을 따릅니다.
