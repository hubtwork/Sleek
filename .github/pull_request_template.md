## What changed and why? / 무엇을 왜 바꿨나요?

<!-- Link an issue if applicable; describe the observable behavior.
관련 이슈가 있다면 링크하고, 외부에서 확인할 수 있는 동작의 변화를 설명해 주세요. -->

## Verification / 검증

<!-- List commands run and results. Note checks that were not run and why.
실행한 명령과 결과를 적어 주세요. 실행하지 않은 검사가 있다면 이유도 알려 주세요. -->

## Code quality review / 코드 품질 리뷰

- [ ] Public interfaces stay small and policies stay behind the correct boundary. /
  공개 인터페이스는 작게 유지했고, 정책은 올바른 모듈 경계 안에 있습니다.
- [ ] Comments explain a non-obvious reason or contract; tests cover distinct behavior. /
  주석은 코드만으로 알기 어려운 이유·계약을 설명하고, 테스트는 서로 다른 동작을 보호합니다.
- [ ] No dead code or redundant tests remain in the changed scope. /
  변경 범위에 데드코드와 중복 테스트를 남기지 않았습니다.

## End-to-end evidence / E2E 증적

- [ ] I ran the relevant E2E on this revision (including docs-only PRs). /
  이 리비전에서 관련 E2E를 실행했습니다(문서만 수정한 PR 포함).
- [ ] I attached an image of the actual result below. /
  실제 실행 결과 이미지를 아래에 첨부했습니다.

- **Scenario and command / 시나리오와 실행 명령:**
- **Revision and result / 리비전과 결과:**
- **CI run, if applicable / 해당 시 CI 실행 링크:**

<!-- Attach a terminal capture, rendered log excerpt, or UI screenshot here.
For non-runtime changes: cargo test --locked -p sleek --test cli
Keep the PR in draft if E2E is missing, failed, or lacks image evidence.
여기에 실제 터미널 출력, 로그 일부, 또는 UI 화면을 이미지로 첨부하세요.
E2E를 실행하지 않았거나 실패했거나 증적 이미지가 없으면 Draft 상태를 유지하세요. -->

## Compatibility or operational impact / 호환성 및 운영 영향

<!-- Mention CLI or policy formats, agent adapters, install paths, or rollout if relevant.
관련된 CLI나 정책 형식, 에이전트 어댑터, 설치 경로, 배포 영향이 있다면 적어 주세요. -->
