# Forge3D

Forge3D — игровой движок и редактор 2D- и 3D-сцен на Rust. В настольном редакторе можно собрать сцену, настроить физику и игровую логику, проверить игру в Play и экспортировать её в самостоятельный Cargo-проект с исходниками рантайма.

## Что нового в 2.2.0

В **Templates → Afterlight** откройте сцену `bridge`. На Lantern Bridge можно рисовать лестницы сохранённой кистью, менять края автотайлов и редактировать подвесную платформу с шарниром и полигональным коллайдером. У дальнего плана есть параллакс, у фонаря — тени и частицы. Архивы редактора содержат редактируемый проект и проверку прохождения обоих уровней. [Инструменты 2D и пример Afterlight](docs/editor.md#afterlight-и-инструменты-22)

## Что нового в 2.1.0

В **Templates → Transit** две станции используют один экран загрузки. Откройте **Tools → Visual Logic**, поставьте точку останова на `departure`, нажмите **Play**, затем **Depart**. Инспектор показывает объекты и переменные работающей игры. Правила можно выполнять по одному, вызывать общий подграф и проверять отдельной командой из архива выпуска. [Пример и команды для Transit](docs/gameplay.md#отладка-переходов-в-transit)

## Что нового в 2.0.0

В **Templates → Prefab Workshop** есть две сцены, базовый префаб маяка и его вариант. Выберите маяк в сцене `assembly`, измените свойство и нажмите **Apply to prefab**. Переключитесь на `gallery` в Hierarchy и проверьте, как вариант унаследовал изменение и сохранил собственный масштаб. Для добавления или удаления дочерних объектов в Inspector есть **Apply child hierarchy to prefab** и **Revert child hierarchy**.

В **Assets → Dependencies** можно выбрать ресурс, указать файл замены и запустить **Validate and reimport**. При ошибке проект сохраняет предыдущие данные. Операции с библиотекой можно отменить через **Project → Undo project edit**. Каждые 30 секунд редактор сохраняет изменения открытого именованного проекта в соседний файл `.draft`. Для восстановления выберите **Project → Recover autosaved project**, затем сохраните проект. В Hierarchy фильтр по имени позволяет показать или скрыть сразу все совпадения.

## Визуальная логика с 1.9.0

Редактор получил эмблему с четырьмя F. В **Tools → Visual Logic…** можно настроить событие, условия и действия, а в Play — увидеть сработавшие правила и значения переменных. Откройте **Templates → Relay Vault**, соберите энергоячейку и нажмите E у ворот. В этом примере правила управляют дверью, HUD, паузой и сохранением. [Руководство по визуальной логике](docs/gameplay.md#визуальная-логика)

## 3D-инструменты с 1.8.0

В **Templates → Signal Foundry** робот обходит печь, поднимается по пандусу и включает датчик на площадке. Управляйте голубым оператором через WASD или стрелки, чтобы добраться до второй площадки. Откройте **Profiler** в нижней панели, чтобы сравнить время физики, игровой логики и отправки команд отрисовки на CPU. [Руководство по 3D-инструментам](docs/editor.md#3d-физика-навигация-и-анимация)

## 2D и Project Hub с 1.7.0

На стартовом экране выберите **Templates → Afterlight**, затем нажмите **Play** и **Enter**. Стрелки или A/D управляют курьером, пробел запускает прыжок. В проекте два тайловых уровня, четыре кадра анимации персонажа и переходы через двери-триггеры. В **Project → Edit scene** откройте `yard` или `bridge` для рисования. Новый проект можно начать с **Empty 2D** или **Empty 3D**. Свои проекты открывайте в **My projects**. [Руководство по 2D](docs/editor.md#2d-сцены)

В 3D-вьюпорте появились куб ориентации XYZ и панель Select, Move, Rotate и Scale. WASD перемещает редакторскую камеру вдоль взгляда, а правая кнопка мыши управляет свободным обзором.

## Rust-проекты с 1.6.0

У игры может быть собственный Cargo-пакет. Сохраните проект, выберите **Project → Initialize Rust game…** и откройте **Inspector → Gameplay components → Add Component → project.spin**. Пакет `game-code` объявляет поля компонента и его систему. Редактор читает схему из собранной игры, а **Play** запускает её в отдельном окне. Экспорт включает тот же пакет. [Скачать пример Rust-Starter](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/download/v1.6.0/Rust-Starter.zip) · [Руководство по Rust-проектам](docs/gameplay.md#rust-проект-игры)

## Скачать Forge3D 2.2.0

| Платформа | Редактор Forge3D | Игра Relay Vault 1.9 |
| --- | --- | --- |
| Windows x64 | [Forge3D.exe · ZIP](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/download/v2.2.0/Forge3D-2.2.0-Windows-x64.zip) | [Relay Vault.exe · ZIP](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/download/v1.9.0/Relay-Vault-1.9.0-Windows-x64.zip) |
| macOS · Apple Silicon | [Forge3D.app · ZIP](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/download/v2.2.0/Forge3D-2.2.0-macOS-arm64.zip) | [Relay Vault.app · ZIP](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/download/v1.9.0/Relay-Vault-1.9.0-macOS-arm64.zip) |

Распакуйте ZIP и откройте EXE или приложение. Mac-сборки имеют ad-hoc подпись без нотарификации Apple. Для запуска Rust не нужен. [Редактируемый проект Relay Vault](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/download/v1.9.0/Relay-Vault.forge-project.json) · [Пример Prefab Workshop](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/download/v2.0.0/Prefab-Workshop.forge-project.json) · [Описание релиза 2.2](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/tag/v2.2.0)

## Первый проект · измените маршрут Cloud Relay

1. Откройте редактор и выберите **Templates → Cloud Relay** на стартовом экране. Другой вариант — скачать [редактируемый проект](https://github.com/hjddfk9fzr-sketch/Forge3D/releases/download/v1.6.0/Cloud-Relay.forge-project.json) и открыть его через **File → Open…**.
2. Нажмите **Play**, затем **Enter**. Двигайтесь клавишами WASD или стрелками, прыгайте пробелом. На первом островном маршруте пройдите через передатчик, затем через выход.
3. Остановите игру. В **Project → Edit scene** выберите сцену `amber`, в **Hierarchy** — объект **Exit arch**. В **Inspector → Gameplay components → RelayGate** поменяйте **Destination** с `vesper` на `finish`.
4. Сохраните через **Project → Save project…**. Затем выберите сцену `launch` через **Project → Edit scene**, нажмите **Play** и начните новый забег. Выход с первой трассы теперь ведёт сразу к финишу. Чтобы восстановить исходный маршрут, верните `vesper`.

В 1.4.2 Inspector строит поля по описанию компонента на Rust. Через **Add Component** можно, например, добавить объекту `workshop.pickup` и задать расстояние подбора. [Пример своего компонента](docs/gameplay.md#компоненты-в-inspector)

## Руководства

| Задача | Где читать |
| --- | --- |
| Импортировать модель, собрать и осветить сцену, изменить префаб | [Редактор сцен и ресурсов](docs/editor.md) |
| Добавить персонажа, ввод, компонент на Rust или скрипт Rhai | [Игровая логика](docs/gameplay.md) |
| Запустить редактор из исходников, экспортировать игру, собрать Android | [Сборка и экспорт](docs/build.md) |
| Подключить редактор к агенту | [Настройка MCP](MCP.md) |
| Открыть старый проект или проверить версию формата | [Совместимость](COMPATIBILITY.md) |
| Посмотреть результаты тестирования и планы | [Проверки выпуска](RELEASE-CHECKS.md) · [Дорожная карта](ROADMAP.md) |
