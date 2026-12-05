# Sleek에 기여하기

[English](CONTRIBUTING.md)

Sleek은 초기 단계입니다. 버그를 발견하면 실행한 명령, 예상 동작과 실제 동작, Sleek
버전, 운영체제를 적어 이슈를 등록해 주세요. 가능하다면 작은 테스트 프로젝트로 재현하고,
인증 정보와 비공개 저장소 정보는 제거해 주세요. 보안 문제는 공개 이슈가 아니라
[보안 정책](SECURITY.ko.md)에 따라 제보해 주세요.

기능을 추가하거나 프로젝트 정책, 사용자용 CLI, 어댑터 인터페이스를 바꾸려면 큰 패치를
작성하기 전에 범위를 논의해 주세요. 누가 이 변경을 필요로 하는지와 완료 기준을 알려주시면
도움이 됩니다.

## 개발 및 검증

안정 버전의 Rust를 사용하고, 저장소 루트에서 다음 검사를 실행합니다.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings -F dead_code
cargo test --locked --workspace
python3 -B scripts/check_crate_boundaries.py
```

[코드 품질 기준](AGENTS.md#code-quality)도 확인해 주세요. CI는 크레이트 의존 방향과
컴파일러가 찾을 수 있는 데드코드를 검사합니다. 딥모듈 여부와 주석·테스트의
필요성은 PR에서 리뷰합니다.

CLI를 변경했다면 기존 지침을 건드리지 않도록 임시 프로젝트에서 직접 실행해 보세요.
외부에서 확인할 수 있는 동작을 보호할 필요가 있을 때 회귀 테스트를 추가해 주세요.
파일시스템이나 특정 에이전트에 의존하는 동작은 `sleek-core`에 넣지 않습니다. CLI 명령이나
설치 경로가 바뀌면 영어와 한국어 README를 함께 수정해 주세요.

## 변경 제출

작업 브랜치나 포크에서 `main`을 대상으로 PR을 엽니다. 한 PR의 변경 범위를 좁게 유지하고,
검증한 내용과 호환성에 미치는 영향을 적어 주세요. `main`의 변경은 PR로만 반영하며,
직접 푸시나 강제 푸시는 하지 않습니다. 필수 검사인 **CI gate**가 통과해야 병합할 수
있습니다. 공개 권한이 없는 프로젝트의 인증 정보, 비공개 프롬프트, 로그를 포함하지 마세요.

문서만 수정한 PR도 최종 리비전에서 E2E를 실행하고 실제 결과 이미지를 PR 본문에
첨부합니다. 실행 동작의 변경이 없다면 `cargo test --locked -p sleek --test cli`를
사용합니다. 터미널 출력, 로그 일부 또는 UI 화면을 이미지로 남기고 해당하는 경우 CI
실행 링크를 적습니다. 검증에 실패했거나 결과 이미지가 없다면 Draft 상태를 유지합니다.
저장소의 작업 수칙은 [AGENTS.md](AGENTS.md)를 참고하세요.

## 릴리스 체크리스트 (메인테이너용)

1. 같은 PR에서 `Cargo.toml`의 워크스페이스 패키지 버전을 변경하고 `Cargo.lock`을 다시
   생성합니다. CI가 통과하면 PR을 병합합니다.
2. GitHub Actions에서 `main`의 **Release**를 수동으로 실행해 배포 대상별 압축 파일과
   체크섬을 게시 없이 검증합니다.
3. GitHub Actions에서 `main`의 **Release**를 실행할 때 **publish**를 켜면 버전에 맞는
   태그가 생성되고 릴리스가 게시됩니다. 버전에 맞는 기존 `vX.Y.Z` 태그를 푸시하는
   방법도 있습니다. 워크플로우는 `main` 이력에 없는 커밋의 태그를 거부합니다.
4. GitHub 릴리스에 플랫폼별 압축 파일, `SHA256SUMS`, `sleek.rb`가 있는지 확인합니다.
   자동화가 `hubtwork/homebrew-tap`에 포뮬러 PR을 열었다면 검토 후 병합합니다.
   그렇지 않으면 첨부된 `sleek.rb`로 탭에 PR을 직접 열고, 포뮬러를 병합한 뒤 Homebrew
   설치를 확인합니다. 탭 PR을 자동으로 열려면 Sleek의 Actions 시크릿에
   `TAP_REPO_TOKEN`을 설정합니다. 토큰의 접근 범위는 `hubtwork/homebrew-tap`으로만
   제한하고 Contents 및 Pull requests 읽기·쓰기 권한을 부여합니다. PR이나 이슈에 토큰을
   공유하지 마세요.
5. `main`의 **Homebrew smoke**를 릴리스 버전(`v` 제외)으로 실행합니다. macOS와
   Linux에서 실제 탭을 통해 설치하고, 임시 프로필에 에이전트 연결이 되는지 확인합니다.
