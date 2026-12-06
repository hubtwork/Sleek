# 명시적 로컬 피드백

[English](feedback.md)

피드백은 대시보드 및 운영 로그와 별도로 보관합니다. 이 명령은 나중에
검토할 교정 신호를 남길 뿐, 규칙을 만들거나 명령 실행 주체를 증명하지
않습니다. Sleek은 에이전트 대화에서 교정을 추론하지 않습니다.

```sh
sleek feedback add --kind verification_gap
sleek feedback list --kind verification_gap --json
sleek feedback remove <목록에서-확인한-ID>
```

`context_missing`, `workflow_mismatch`, `tool_friction`,
`verification_gap`, `other` 중 하나를 선택합니다. 선택한 유형과 분 단위 기록
시각, 스키마 정보와 로컬 검토용 식별자만 저장합니다. 자유 입력, 세션 ID,
프롬프트, 에이전트 출력은 받지 않습니다. 턴과 연결하거나 프로필을 바꾸거나
규칙 후보를 만들지 않으며, 외부로 전송하지 않습니다.

대화 원문은 저장하지 않지만 기록 시각 자체는 활동 정보입니다. Sleek 홈은 공유나
동기화 폴더가 아닌 개인 로컬 폴더로 두세요. 같은 계정으로 실행되는 다른 프로그램의
접근을 차단하는 기능은 아닙니다.

저장 위치는 `$SLEEK_HOME/state/feedback`(기본값 `~/.sleek/state/feedback`)입니다.
운영 로그의 보존 기간은 적용하지 않습니다. 최대 1,000개까지 보관하며, 가득
차면 기존 기록을 지우지 않고 새 기록을 거부합니다. `list`와 `remove`로 직접
검토하고 지울 수 있습니다. `SLEEK_OBSERVABILITY=off`이면 새로 기록하지
않지만 기존 기록은 확인하거나 지울 수 있습니다. 저장이 실패하면 명령도 실패합니다.

## 개인 교정 후보 미리보기

`sleek feedback preview <목록에서-확인한-ID> --template stale-e2e-v1 [--json]`
는 적용 전에 검토할 규칙과 재실행 조건을 보여줍니다. `verification_gap`
기록만으로 누락 원인을 확정할 수 없으므로 템플릿은 직접 고릅니다.
선택한 기록이 남아 있고 분류가 맞아야 합니다. 미리보기는 읽기 전용이며,
실제 검사를 실행하거나 승인·규칙을 저장하지 않습니다.
