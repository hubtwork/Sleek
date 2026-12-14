# 등록 프로젝트 조회

[English](project-inspection.md)

Sleek에 등록된 프로젝트의 커밋된 코드만 확인할 때 쓰는 흐름입니다. 편집이나
커밋하지 않은 로컬 변경 확인 용도가 아니며, 어느 디렉터리에서 실행하든
워크트리를 열지 않습니다.

1. `sleek project list --json`으로 프로젝트를 찾습니다. 일치하는 프로젝트가
   없거나 모호하면 물어보세요. 현재 폴더를 보고 프로젝트를 추측하지 않습니다.
2. `sleek project inspect demo --json`으로 등록된 기준 브랜치를 갱신하고
   전체 커밋 ID를 받습니다. 로컬 저장소는 현재 체크아웃이나 작업 파일이 아닌 등록된
   브랜치의 커밋을 사용합니다. 원격 저장소는 현재 기본 브랜치를 확인합니다.
   갱신이 실패하면 오류로 알려주고 캐시의 과거 커밋으로 몰래 대체하지 않습니다.
3. 관련 조회에는 같은 프로젝트 ID와 전체 커밋 ID를 사용합니다.

```sh
sleek project search demo "$COMMIT" 'map[key]' --limit 10 --json
sleek project read demo "$COMMIT" 'src/example.rs' --json
sleek project read demo "$COMMIT" 'src/example.rs' --lines 8-12 --json
sleek project search demo "$COMMIT" 'map[key]' --path src --limit 10 --json
```

`--lines START-END`는 1부터 시작하며 양 끝 줄을 포함합니다. JSON은 줄바꿈을 보존하고 요청 범위, 실제 범위(비어 있으면 null), `has_before`, `eof`를 반환합니다. 끝은 EOF에서 잘리며 시작이 EOF를 넘으면 빈 텍스트입니다. 잘못된 범위, 0 또는 역순 범위는 `invalid_line_range` 오류입니다. 전체 파일은 기존 1 MiB 이하의 일반 UTF-8 파일 조건을 충족해야 합니다.

`--path PATH`로 일반 파일 하나 또는 디렉터리와 그 하위 항목을 검색합니다. 대괄호를 포함할 수 있는 저장소 상대 경로를 그대로 지정하며 끝에 슬래시를 붙이지 않습니다. 경로가 없으면 오류이고, 경로는 있지만 일치 항목이 없으면 성공입니다. 개수 제한은 범위 안에서 적용되며 JSON의 `scope`에 지정한 경로가 표시됩니다.

검색은 대소문자를 구분하며 정규식이 아닌 문자열과 비교합니다. 결과에는 저장소
상대 경로와 1부터 시작하는 줄 번호, 해당 줄의 내용이 들어갑니다. `truncated`가
참이면 결과가 일부만 표시된 것입니다. 읽기는 Git이 추적하는 텍스트 파일의 정확한
저장소 상대 경로를 받으며, 심볼릭 링크나 저장소 밖 경로는 따라가지 않습니다.
조회 결과를 보고할 때 사용한 커밋과 경로 또는 줄 번호를 남기세요.

`inspect`는 Sleek이 관리하는 bare 캐시로 Git 데이터를 가져옵니다.
`read`와 `search`는 다시 fetch하지 않으며, 마지막으로 성공한 조회 기준에서
도달할 수 있는 커밋만 읽습니다. 기준 브랜치의 이력이 다시 쓰이면 새 조회 이후
이전 커밋을 읽을 수 없게 될 수 있습니다. 다른 커밋으로 몰래 대체하지 않습니다.
원본 체크아웃은 읽지 않고 작업용 워크트리도 만들지 않습니다. 세 명령에는 Git만
필요하고 GitHub CLI는 필요하지 않습니다.

## 후보 미리보기와 조회

프로젝트를 조회한 뒤 정확한 줄 범위와 민감하지 않은 발견 사항 한 건을 지정합니다.
아래 예시는 파이프로 미리보기 한 건을 새 프로세스에 전달합니다.

```sh
sleek project preview demo "$COMMIT" docs/export.md --lines 3-4 --finding '배치 경로 확인' --json |
  sleek project lookup demo "$COMMIT" 경로 --stdin --json
```

두 명령 모두 읽기 전용입니다. 캐시 갱신, 워크트리 생성, 대화 수집, 후보 저장,
결정 승인을 수행하지 않습니다. 셸 기록과 프로세스 목록에는 인자가 남을 수 있습니다.
참조값은 프로젝트, 원 커밋, 경로, 전체 범위, 원문과 발견 사항을 묶습니다.
누구나 계산할 수 있으며 후보에는 어떠한 승인 권한도 없습니다.

발견 사항은 제어 문자가 없는 1024바이트 이하의 한 줄로 지정합니다. 공백만 있는
입력은 거부합니다. 조회는 표준 입력으로 미리보기 JSON 1~16줄(총 8 MiB 이하)을
받습니다. 전체를 검증한 뒤 발견 사항이나 인용 원문에 검색 문자열이 있는 후보를
대소문자를 구분해 찾습니다. 중복을 제거하고 입력 순서를 유지합니다. 결과가 없으면
빈 목록과 `not_found`를 반환합니다.

비교 커밋은 `checked_at`에 표시하고 원 커밋은 개별 결과에 보존합니다. 두 커밋 모두
같은 등록 프로젝트에서 읽을 수 있어야 합니다. 프로젝트 불일치는 `invalid_scope`,
변조된 후보는 `invalid_candidate`, 조회 불가 또는 불완전한 줄 범위는
`unverifiable_source`, 인용한 줄의 변경은 `stale_source`로 처리합니다.
같은 위치의 원문이 일치해도 내용의 사실 여부, 현재 적용 가능성, 최신성은 따로 확인하세요.

## 이름이 지정된 승인 결정 찾기

승인된 결정은 기존 문서에 그대로 둡니다. 특정 결정을 지정하려면
`.sleek/decisions/<decision-id>.ref`에 저장소 기준 문서 경로를 한 줄로
커밋하세요. 예를 들어 `.sleek/decisions/output.ref`에
`docs/decisions/001-output.md`를 적습니다. 더 새로운 초안이 생겨도 이
참조는 바뀌지 않습니다.

```sh
sleek project decision demo "$COMMIT" output --json
```

같은 Git 스냅샷의 커밋, 참조 파일, 문서 경로와 본문을 반환합니다.
참조가 없거나 잘못됐다면 실패를 알리고 로컬 파일이나 최신 초안으로
대체하지 않습니다. 참조는 프로젝트가 선택한 결정을 나타냅니다. Sleek이
검토 여부를 증명하거나 문서 내용을 실행하는 기능은 아닙니다.

JSON 오류의 `error.next`가 `inspect_project`이면 프로젝트를 다시
조회합니다. `confirm_decision`이면 조회한 스냅샷에서 결정을 찾을 수
없으므로 적용할 결정을 확인합니다. 다른 오류는 다음 행동을 지정하지 않습니다.

## 선택 사항: GitHub 저장소 식별자

Git 접속 주소와 GitHub API의 대상은 별개입니다. 예를 들어 Git SSH 별칭으로는
API 호스트를 알 수 없습니다.

```sh
sleek project add upstream --description 'Upstream app' \
  --remote ssh://git@work-ssh/team/app.git \
  --github-host github.example.org --github-repo team/app
sleek project github upstream --json
```

두 GitHub 필드를 모두 지정하거나 모두 생략하세요. 명시적으로 GitHub 명령을
실행할 때만 해당 호스트/저장소를 조회하며 그 호스트에 인증된 GitHub CLI가
필요합니다. Sleek은 GitHub 자격 증명을 저장하거나 관리하지 않습니다. 등록
정보에는 자격 증명을 넣지 마세요.

이 대화형 명령은 해당 호스트에 저장된 `gh` 인증을 사용합니다.
호스트별 인증을 덮어쓸 수 있는 `GH_TOKEN`, `GITHUB_TOKEN`,
`GH_ENTERPRISE_TOKEN`, `GITHUB_ENTERPRISE_TOKEN` 환경 변수는 넘기지 않습니다.
