//! Lightweight localization for terminal and GUI messages.
//!
//! Defaults to English (`Locale::En`) in code and supports Spanish (`es`),
//! Portuguese (`pt`), Chinese (`zh`), Russian (`ru`), and French (`fr`).

use std::env;
use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Es,
    Pt,
    Zh,
    Ru,
    Fr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Messages {
    pub scanning: &'static str,
    pub retry: &'static str,
    pub failed: &'static str,
    pub success: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuiMessages {
    pub app_title: &'static str,
    pub app_subtitle: &'static str,
    pub main_menu_tooltip: &'static str,
    pub menu_test_auth: &'static str,
    pub menu_welcome_tour: &'static str,
    pub menu_about: &'static str,
    pub menu_quit: &'static str,
    pub preview_starting: &'static str,
    pub preview_face_detected: &'static str,
    pub preview_no_face: &'static str,
    pub preview_camera_busy: &'static str,
    pub faces_group_title: &'static str,
    pub faces_empty_title: &'static str,
    pub faces_empty_description: &'static str,
    pub add_face_button: &'static str,
    pub add_face_tooltip: &'static str,
    pub add_face_limit_tooltip: &'static str,
    pub add_dialog_title: &'static str,
    pub add_dialog_body: &'static str,
    pub alias_row_title: &'static str,
    pub cancel: &'static str,
    pub enroll: &'static str,
    pub enrolling: &'static str,
    pub improve_tooltip: &'static str,
    pub rename_tooltip: &'static str,
    pub delete_tooltip: &'static str,
    pub rename_dialog_title: &'static str,
    pub save: &'static str,
    pub delete_dialog_title: &'static str,
    pub delete_dialog_body: &'static str,
    pub revoke: &'static str,
    pub settings_group_title: &'static str,
    pub account_row_title: &'static str,
    pub account_unknown: &'static str,
    pub account_root_warning: &'static str,
    pub account_active_subtitle: &'static str,
    pub camera_row_title: &'static str,
    pub camera_row_subtitle: &'static str,
    pub no_ir_camera: &'static str,
    pub threshold_row_title: &'static str,
    pub test_row_title: &'static str,
    pub test_row_subtitle: &'static str,
    pub test_button: &'static str,
    pub testing: &'static str,
    pub toast_face_matched: &'static str,
    pub toast_face_not_matched: &'static str,
    pub toast_enrolled: &'static str,
    pub toast_improved: &'static str,
    pub toast_renamed: &'static str,
    pub toast_revoked: &'static str,
    pub toast_cancelled: &'static str,
    pub toast_helper_missing: &'static str,
    pub toast_user_unknown: &'static str,
    pub toast_alias_empty: &'static str,
    pub toast_no_result: &'static str,
    pub default_face_prefix: &'static str,
    pub captures_word: &'static str,
    pub of_word: &'static str,
    pub faces_enrolled_word: &'static str,
    pub threshold_hint_prefix: &'static str,
    pub about_comments: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WelcomeMessages {
    pub skip: &'static str,
    pub previous_tooltip: &'static str,
    pub next_tooltip: &'static str,
    pub slide1_title: &'static str,
    pub slide1_body: &'static str,
    pub slide2_title: &'static str,
    pub slide2_body: &'static str,
    pub slide3_title: &'static str,
    pub slide3_body: &'static str,
    pub slide4_empty_title: &'static str,
    pub slide4_empty_body: &'static str,
    pub slide4_empty_button: &'static str,
    pub slide4_ready_title: &'static str,
    pub slide4_ready_body: &'static str,
    pub slide4_ready_button: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnrollDialogMessages {
    pub title_enroll: &'static str,
    pub title_improve: &'static str,
    pub authorizing: &'static str,
    pub look_at_camera: &'static str,
    pub position_face: &'static str,
    pub capturing_progress: &'static str,
    pub done_enroll: &'static str,
    pub done_improve: &'static str,
    pub failed_title: &'static str,
    pub close: &'static str,
    pub done_button: &'static str,
}

const EN_MESSAGES: Messages = Messages {
    scanning: "Look at the camera to authenticate",
    retry: "Face not recognized, please try again",
    failed: "Error: Could not recognize face",
    success: "Face recognized",
};

const ES_MESSAGES: Messages = Messages {
    scanning: "Mire la cámara para autenticar",
    retry: "Rostro no reconocido, reintente nuevamente",
    failed: "Error: No se pudo reconocer el rostro",
    success: "Rostro reconocido",
};

const PT_MESSAGES: Messages = Messages {
    scanning: "Olhe para a câmera para autenticar",
    retry: "Rosto não reconhecido, tente novamente",
    failed: "Erro: Não foi possível reconhecer o rosto",
    success: "Rosto reconhecido",
};

const ZH_MESSAGES: Messages = Messages {
    scanning: "请看向摄像头以进行身份验证",
    retry: "未识别到人脸，请重试",
    failed: "错误：无法识别人脸",
    success: "人脸已识别",
};

const RU_MESSAGES: Messages = Messages {
    scanning: "Посмотрите на камеру для аутентификации",
    retry: "Лицо не распознано, повторите попытку",
    failed: "Ошибка: Не удалось распознать лицо",
    success: "Лицо распознано",
};

const FR_MESSAGES: Messages = Messages {
    scanning: "Regardez la caméra pour vous authentifier",
    retry: "Visage non reconnu, veuillez réessayer",
    failed: "Erreur : Impossible de reconnaître le visage",
    success: "Visage reconnu",
};

const EN_GUI: GuiMessages = GuiMessages {
    app_title: "Face Authentication",
    app_subtitle: "Infrared biometric unlock",
    main_menu_tooltip: "Main Menu",
    menu_test_auth: "_Test Authentication",
    menu_welcome_tour: "_Welcome Tour",
    menu_about: "_About Face Authentication",
    menu_quit: "_Quit",
    preview_starting: "Starting camera…",
    preview_face_detected: "Face detected",
    preview_no_face: "No face detected",
    preview_camera_busy: "Camera in use by authentication helper…",
    faces_group_title: "Enrolled Faces",
    faces_empty_title: "No Faces Enrolled",
    faces_empty_description: "Add a face to unlock your session and authorize sudo.",
    add_face_button: "_Add Face",
    add_face_tooltip: "Enroll a new face profile",
    add_face_limit_tooltip: "Maximum number of enrolled faces reached",
    add_dialog_title: "Add Face",
    add_dialog_body: "Choose an alias for this face before capturing 5 IR frames.",
    alias_row_title: "Face Alias",
    cancel: "_Cancel",
    enroll: "_Enroll",
    enrolling: "Enrolling…",
    improve_tooltip: "Improve recognition for this face",
    rename_tooltip: "Rename face",
    delete_tooltip: "Revoke and permanently delete this face",
    rename_dialog_title: "Rename Face",
    save: "_Save",
    delete_dialog_title: "Revoke Face?",
    delete_dialog_body: "This permanently removes the stored biometric templates for this face. You will need to enroll it again to use it.",
    revoke: "_Revoke",
    settings_group_title: "Camera & Recognition",
    account_row_title: "Account",
    account_unknown: "Unknown — enrollment and testing are disabled",
    account_root_warning: "Running as root — close this window and launch without sudo",
    account_active_subtitle: "Faces and tests apply to this user account",
    camera_row_title: "IR Camera",
    camera_row_subtitle: "Infrared sensor used for authentication",
    no_ir_camera: "No IR camera found",
    threshold_row_title: "Similarity Threshold",
    test_row_title: "Verify Recognition",
    test_row_subtitle: "Compare the live IR feed against your enrolled faces",
    test_button: "_Test",
    testing: "Testing…",
    toast_face_matched: "Face recognized",
    toast_face_not_matched: "Face not recognized",
    toast_enrolled: "Face enrolled successfully",
    toast_improved: "Recognition data improved",
    toast_renamed: "Face alias updated",
    toast_revoked: "Face permanently revoked",
    toast_cancelled: "Cancelled — administrator authentication required",
    toast_helper_missing: "pkexec or the helper binary was not found",
    toast_user_unknown: "Cannot determine the current user",
    toast_alias_empty: "Please enter a non-empty face alias",
    toast_no_result: "Helper produced no result",
    default_face_prefix: "Face",
    captures_word: "captures",
    of_word: "of",
    faces_enrolled_word: "faces enrolled",
    threshold_hint_prefix: "Higher = stricter. System minimum",
    about_comments: "Windows Hello–style infrared facial authentication for Linux.",
};

const ES_GUI: GuiMessages = GuiMessages {
    app_title: "Autenticación Facial",
    app_subtitle: "Desbloqueo biométrico infrarrojo",
    main_menu_tooltip: "Menú principal",
    menu_test_auth: "_Probar autenticación",
    menu_welcome_tour: "_Recorrido de bienvenida",
    menu_about: "_Acerca de Autenticación Facial",
    menu_quit: "_Salir",
    preview_starting: "Iniciando cámara…",
    preview_face_detected: "Rostro detectado",
    preview_no_face: "No se detecta rostro",
    preview_camera_busy: "Cámara en uso por el asistente de autenticación…",
    faces_group_title: "Rostros registrados",
    faces_empty_title: "Sin rostros registrados",
    faces_empty_description: "Añade un rostro para desbloquear tu sesión y autorizar sudo.",
    add_face_button: "_Añadir rostro",
    add_face_tooltip: "Registrar un nuevo perfil facial",
    add_face_limit_tooltip: "Se alcanzó el límite máximo de rostros registrados",
    add_dialog_title: "Añadir rostro",
    add_dialog_body: "Elige un alias para este rostro antes de capturar 5 fotogramas IR.",
    alias_row_title: "Alias del rostro",
    cancel: "_Cancelar",
    enroll: "_Registrar",
    enrolling: "Registrando…",
    improve_tooltip: "Mejorar reconocimiento de este rostro",
    rename_tooltip: "Renombrar rostro",
    delete_tooltip: "Revocar y eliminar permanentemente este rostro",
    rename_dialog_title: "Renombrar rostro",
    save: "_Guardar",
    delete_dialog_title: "¿Revocar rostro?",
    delete_dialog_body: "Esto eliminará permanentemente las plantillas biométricas guardadas de este rostro. Tendrás que volver a registrarlo para usarlo.",
    revoke: "_Revocar",
    settings_group_title: "Cámara y reconocimiento",
    account_row_title: "Cuenta",
    account_unknown: "Desconocida — el registro y las pruebas están desactivados",
    account_root_warning: "Ejecutándose como root — cierra esta ventana y ábrela sin sudo",
    account_active_subtitle: "Los rostros y pruebas se aplican a esta cuenta",
    camera_row_title: "Cámara IR",
    camera_row_subtitle: "Sensor infrarrojo usado para autenticar",
    no_ir_camera: "No se encontró cámara IR",
    threshold_row_title: "Umbral de similitud",
    test_row_title: "Comprobar reconocimiento",
    test_row_subtitle: "Compara la cámara IR en vivo con tus rostros registrados",
    test_button: "_Probar",
    testing: "Probando…",
    toast_face_matched: "Rostro reconocido",
    toast_face_not_matched: "Rostro no reconocido",
    toast_enrolled: "Rostro registrado correctamente",
    toast_improved: "Datos de reconocimiento mejorados",
    toast_renamed: "Alias actualizado",
    toast_revoked: "Rostro revocado permanentemente",
    toast_cancelled: "Cancelado — se requiere autenticación de administrador",
    toast_helper_missing: "No se encontró pkexec o el binario auxiliar",
    toast_user_unknown: "No se pudo determinar el usuario actual",
    toast_alias_empty: "Introduce un alias válido para el rostro",
    toast_no_result: "El asistente no devolvió ningún resultado",
    default_face_prefix: "Rostro",
    captures_word: "capturas",
    of_word: "de",
    faces_enrolled_word: "rostros registrados",
    threshold_hint_prefix: "Mayor = más estricto. Mínimo del sistema",
    about_comments: "Autenticación facial infrarroja estilo Windows Hello para Linux.",
};

const PT_GUI: GuiMessages = GuiMessages {
    app_title: "Autenticação Facial",
    app_subtitle: "Desbloqueio biométrico infravermelho",
    main_menu_tooltip: "Menu principal",
    menu_test_auth: "_Testar autenticação",
    menu_welcome_tour: "_Tour de boas-vindas",
    menu_about: "_Sobre Autenticação Facial",
    menu_quit: "_Sair",
    preview_starting: "Iniciando câmera…",
    preview_face_detected: "Rosto detectado",
    preview_no_face: "Nenhum rosto detectado",
    preview_camera_busy: "Câmera em uso pelo assistente de autenticação…",
    faces_group_title: "Rostos cadastrados",
    faces_empty_title: "Nenhum rosto cadastrado",
    faces_empty_description: "Adicione um rosto para desbloquear a sessão e autorizar sudo.",
    add_face_button: "_Adicionar rosto",
    add_face_tooltip: "Cadastrar um novo perfil facial",
    add_face_limit_tooltip: "Limite máximo de rostos cadastrados atingido",
    add_dialog_title: "Adicionar rosto",
    add_dialog_body: "Escolha um apelido para este rosto antes de capturar 5 quadros IR.",
    alias_row_title: "Apelido do rosto",
    cancel: "_Cancelar",
    enroll: "_Cadastrar",
    enrolling: "Cadastrando…",
    improve_tooltip: "Melhorar reconhecimento deste rosto",
    rename_tooltip: "Renomear rosto",
    delete_tooltip: "Revogar e excluir permanentemente este rosto",
    rename_dialog_title: "Renomear rosto",
    save: "_Salvar",
    delete_dialog_title: "Revogar rosto?",
    delete_dialog_body: "Isso removerá permanentemente os modelos biométricos armazenados deste rosto. Será necessário cadastrá-lo novamente.",
    revoke: "_Revogar",
    settings_group_title: "Câmera e reconhecimento",
    account_row_title: "Conta",
    account_unknown: "Desconhecida — cadastro e testes desativados",
    account_root_warning: "Executando como root — feche e abra sem sudo",
    account_active_subtitle: "Os rostos e testes aplicam-se a esta conta",
    camera_row_title: "Câmera IR",
    camera_row_subtitle: "Sensor infravermelho usado na autenticação",
    no_ir_camera: "Nenhuma câmera IR encontrada",
    threshold_row_title: "Limite de similaridade",
    test_row_title: "Verificar reconhecimento",
    test_row_subtitle: "Compare a câmera IR ao vivo com seus rostos cadastrados",
    test_button: "_Testar",
    testing: "Testando…",
    toast_face_matched: "Rosto reconhecido",
    toast_face_not_matched: "Rosto não reconhecido",
    toast_enrolled: "Rosto cadastrado com sucesso",
    toast_improved: "Dados de reconhecimento aprimorados",
    toast_renamed: "Apelido atualizado",
    toast_revoked: "Rosto revogado permanentemente",
    toast_cancelled: "Cancelado — autenticação de administrador necessária",
    toast_helper_missing: "pkexec ou o binário auxiliar não foi encontrado",
    toast_user_unknown: "Não foi possível determinar o usuário atual",
    toast_alias_empty: "Digite um apelido válido para o rosto",
    toast_no_result: "O assistente não retornou resultado",
    default_face_prefix: "Rosto",
    captures_word: "capturas",
    of_word: "de",
    faces_enrolled_word: "rostos cadastrados",
    threshold_hint_prefix: "Maior = mais rigoroso. Mínimo do sistema",
    about_comments: "Autenticação facial infravermelha estilo Windows Hello para Linux.",
};

const ZH_GUI: GuiMessages = GuiMessages {
    app_title: "人脸认证",
    app_subtitle: "红外生物识别解锁",
    main_menu_tooltip: "主菜单",
    menu_test_auth: "测试认证(_T)",
    menu_welcome_tour: "欢迎导览(_W)",
    menu_about: "关于人脸认证(_A)",
    menu_quit: "退出(_Q)",
    preview_starting: "正在启动摄像头…",
    preview_face_detected: "已检测到人脸",
    preview_no_face: "未检测到人脸",
    preview_camera_busy: "摄像头正被认证助手占用…",
    faces_group_title: "已录入的人脸",
    faces_empty_title: "尚未录入人脸",
    faces_empty_description: "添加人脸以解锁会话并授权 sudo。",
    add_face_button: "添加人脸(_A)",
    add_face_tooltip: "录入新的人脸配置",
    add_face_limit_tooltip: "已达到最大人脸录入数量",
    add_dialog_title: "添加人脸",
    add_dialog_body: "在采集 5 帧红外图像前，为此人脸设置一个名称。",
    alias_row_title: "人脸名称",
    cancel: "取消(_C)",
    enroll: "录入(_E)",
    enrolling: "正在录入…",
    improve_tooltip: "优化此人脸的识别效果",
    rename_tooltip: "重命名人脸",
    delete_tooltip: "永久撤销并删除此人脸",
    rename_dialog_title: "重命名人脸",
    save: "保存(_S)",
    delete_dialog_title: "撤销此人脸？",
    delete_dialog_body: "此操作将永久删除该人脸已存储的生物特征模板。若要再次使用，需要重新录入。",
    revoke: "撤销(_R)",
    settings_group_title: "摄像头与识别",
    account_row_title: "账户",
    account_unknown: "未知 — 已禁用录入与测试",
    account_root_warning: "正以 root 运行 — 请关闭窗口并在不使用 sudo 的情况下启动",
    account_active_subtitle: "人脸数据与测试均应用于此用户账户",
    camera_row_title: "红外摄像头",
    camera_row_subtitle: "用于人脸认证的红外传感器",
    no_ir_camera: "未找到红外摄像头",
    threshold_row_title: "相似度阈值",
    test_row_title: "验证识别",
    test_row_subtitle: "将实时红外画面与已录入的人脸进行比对",
    test_button: "测试(_T)",
    testing: "正在测试…",
    toast_face_matched: "人脸已识别",
    toast_face_not_matched: "未识别到人脸",
    toast_enrolled: "人脸录入成功",
    toast_improved: "识别数据已优化",
    toast_renamed: "人脸名称已更新",
    toast_revoked: "人脸已永久撤销",
    toast_cancelled: "已取消 — 需要管理员身份验证",
    toast_helper_missing: "未找到 pkexec 或辅助程序",
    toast_user_unknown: "无法确定当前用户",
    toast_alias_empty: "请输入有效的人脸名称",
    toast_no_result: "辅助程序未返回结果",
    default_face_prefix: "人脸",
    captures_word: "次采集",
    of_word: "/",
    faces_enrolled_word: "个人脸已录入",
    threshold_hint_prefix: "数值越高越严格。系统最低值",
    about_comments: "适用于 Linux 的 Windows Hello 风格红外人脸认证。",
};

const RU_GUI: GuiMessages = GuiMessages {
    app_title: "Распознавание лица",
    app_subtitle: "Инфракрасная биометрическая разблокировка",
    main_menu_tooltip: "Главное меню",
    menu_test_auth: "_Проверить аутентификацию",
    menu_welcome_tour: "_Обзор возможностей",
    menu_about: "_О программе",
    menu_quit: "_Выход",
    preview_starting: "Запуск камеры…",
    preview_face_detected: "Лицо обнаружено",
    preview_no_face: "Лицо не обнаружено",
    preview_camera_busy: "Камера используется службой аутентификации…",
    faces_group_title: "Сохранённые лица",
    faces_empty_title: "Нет сохранённых лиц",
    faces_empty_description: "Добавьте лицо для разблокировки сеанса и подтверждения sudo.",
    add_face_button: "_Добавить лицо",
    add_face_tooltip: "Зарегистрировать новый профиль лица",
    add_face_limit_tooltip: "Достигнут лимит сохранённых лиц",
    add_dialog_title: "Добавить лицо",
    add_dialog_body: "Укажите название для этого лица перед захватом 5 ИК-кадров.",
    alias_row_title: "Название лица",
    cancel: "_Отмена",
    enroll: "_Зарегистрировать",
    enrolling: "Регистрация…",
    improve_tooltip: "Улучшить распознавание этого лица",
    rename_tooltip: "Переименовать лицо",
    delete_tooltip: "Отозвать и безвозвратно удалить это лицо",
    rename_dialog_title: "Переименовать лицо",
    save: "_Сохранить",
    delete_dialog_title: "Отозвать лицо?",
    delete_dialog_body: "Биометрические шаблоны этого лица будут безвозвратно удалены. Для повторного использования потребуется новая регистрация.",
    revoke: "_Отозвать",
    settings_group_title: "Камера и распознавание",
    account_row_title: "Учётная запись",
    account_unknown: "Неизвестна — регистрация и проверка отключены",
    account_root_warning: "Запущено от root — закройте окно и запустите без sudo",
    account_active_subtitle: "Лица и проверки применяются к этой учётной записи",
    camera_row_title: "ИК-камера",
    camera_row_subtitle: "Инфракрасный датчик для аутентификации",
    no_ir_camera: "ИК-камера не найдена",
    threshold_row_title: "Порог сходства",
    test_row_title: "Проверить распознавание",
    test_row_subtitle: "Сравнить изображение с ИК-камеры с сохранёнными лицами",
    test_button: "_Проверить",
    testing: "Проверка…",
    toast_face_matched: "Лицо распознано",
    toast_face_not_matched: "Лицо не распознано",
    toast_enrolled: "Лицо успешно зарегистрировано",
    toast_improved: "Данные распознавания улучшены",
    toast_renamed: "Название обновлено",
    toast_revoked: "Лицо безвозвратно отозвано",
    toast_cancelled: "Отменено — требуется аутентификация администратора",
    toast_helper_missing: "Не найден pkexec или вспомогательная программа",
    toast_user_unknown: "Не удалось определить текущего пользователя",
    toast_alias_empty: "Введите непустое название для лица",
    toast_no_result: "Вспомогательная программа не вернула результат",
    default_face_prefix: "Лицо",
    captures_word: "снимков",
    of_word: "из",
    faces_enrolled_word: "лиц сохранено",
    threshold_hint_prefix: "Выше = строже. Минимум системы",
    about_comments: "Инфракрасная аутентификация по лицу в стиле Windows Hello для Linux.",
};

const FR_GUI: GuiMessages = GuiMessages {
    app_title: "Authentification faciale",
    app_subtitle: "Déverrouillage biométrique infrarouge",
    main_menu_tooltip: "Menu principal",
    menu_test_auth: "_Tester l’authentification",
    menu_welcome_tour: "_Visite de bienvenue",
    menu_about: "À _propos d’Authentification faciale",
    menu_quit: "_Quitter",
    preview_starting: "Démarrage de la caméra…",
    preview_face_detected: "Visage détecté",
    preview_no_face: "Aucun visage détecté",
    preview_camera_busy: "Caméra utilisée par l’assistant d’authentification…",
    faces_group_title: "Visages enregistrés",
    faces_empty_title: "Aucun visage enregistré",
    faces_empty_description: "Ajoutez un visage pour déverrouiller votre session et autoriser sudo.",
    add_face_button: "_Ajouter un visage",
    add_face_tooltip: "Enregistrer un nouveau profil facial",
    add_face_limit_tooltip: "Nombre maximal de visages enregistrés atteint",
    add_dialog_title: "Ajouter un visage",
    add_dialog_body: "Choisissez un nom pour ce visage avant de capturer 5 images IR.",
    alias_row_title: "Nom du visage",
    cancel: "_Annuler",
    enroll: "_Enregistrer",
    enrolling: "Enregistrement…",
    improve_tooltip: "Améliorer la reconnaissance de ce visage",
    rename_tooltip: "Renommer ce visage",
    delete_tooltip: "Révoquer et supprimer définitivement ce visage",
    rename_dialog_title: "Renommer le visage",
    save: "_Enregistrer",
    delete_dialog_title: "Révoquer le visage ?",
    delete_dialog_body: "Les modèles biométriques enregistrés pour ce visage seront supprimés définitivement. Vous devrez l’enregistrer à nouveau pour l’utiliser.",
    revoke: "_Révoquer",
    settings_group_title: "Caméra et reconnaissance",
    account_row_title: "Compte",
    account_unknown: "Inconnu — enregistrement et tests désactivés",
    account_root_warning: "Exécuté en tant que root — fermez et relancez sans sudo",
    account_active_subtitle: "Les visages et tests s’appliquent à ce compte",
    camera_row_title: "Caméra IR",
    camera_row_subtitle: "Capteur infrarouge utilisé pour l’authentification",
    no_ir_camera: "Aucune caméra IR trouvée",
    threshold_row_title: "Seuil de similarité",
    test_row_title: "Vérifier la reconnaissance",
    test_row_subtitle: "Comparer le flux IR en direct avec vos visages enregistrés",
    test_button: "_Tester",
    testing: "Test en cours…",
    toast_face_matched: "Visage reconnu",
    toast_face_not_matched: "Visage non reconnu",
    toast_enrolled: "Visage enregistré avec succès",
    toast_improved: "Données de reconnaissance améliorées",
    toast_renamed: "Nom du visage mis à jour",
    toast_revoked: "Visage révoqué définitivement",
    toast_cancelled: "Annulé — authentification administrateur requise",
    toast_helper_missing: "pkexec ou le binaire auxiliaire est introuvable",
    toast_user_unknown: "Impossible de déterminer l’utilisateur actuel",
    toast_alias_empty: "Veuillez saisir un nom non vide",
    toast_no_result: "L’assistant n’a renvoyé aucun résultat",
    default_face_prefix: "Visage",
    captures_word: "captures",
    of_word: "sur",
    faces_enrolled_word: "visages enregistrés",
    threshold_hint_prefix: "Plus élevé = plus strict. Minimum système",
    about_comments: "Authentification faciale infrarouge de type Windows Hello pour Linux.",
};

const EN_WELCOME: WelcomeMessages = WelcomeMessages {
    skip: "_Skip",
    previous_tooltip: "Previous",
    next_tooltip: "Next",
    slide1_title: "Welcome to Face Authentication",
    slide1_body: "Unlock your Linux desktop and authorize sudo seamlessly using your infrared camera.",
    slide2_title: "Fast & Private Infrared Recognition",
    slide2_body: "Your IR sensor works even in the dark and keeps all biometric data stored locally on your PC.",
    slide3_title: "Manage Up to 5 Faces",
    slide3_body: "Save named profiles (for example with or without glasses), tune accuracy, or revoke any face anytime.",
    slide4_empty_title: "Start by Enrolling Your First Face!",
    slide4_empty_body: "Look naturally at the camera while we capture 5 quick infrared frames.",
    slide4_empty_button: "_Enroll First Face",
    slide4_ready_title: "You’re All Set",
    slide4_ready_body: "Your enrolled faces are ready to unlock your session and authorize sudo.",
    slide4_ready_button: "_Continue",
};

const ES_WELCOME: WelcomeMessages = WelcomeMessages {
    skip: "_Omitir",
    previous_tooltip: "Anterior",
    next_tooltip: "Siguiente",
    slide1_title: "Bienvenido a Autenticación Facial",
    slide1_body: "Desbloquea tu escritorio Linux y autoriza sudo al instante usando tu cámara infrarroja.",
    slide2_title: "Reconocimiento infrarrojo rápido y privado",
    slide2_body: "Tu sensor IR funciona incluso a oscuras y guarda todos tus datos biométricos solo en tu equipo.",
    slide3_title: "Gestiona hasta 5 rostros",
    slide3_body: "Guarda perfiles con alias (con o sin gafas), ajusta la precisión y revoca cualquier rostro cuando quieras.",
    slide4_empty_title: "¡Empieza registrando tu primer rostro!",
    slide4_empty_body: "Mira de frente a la cámara con naturalidad mientras capturamos 5 fotogramas infrarrojos.",
    slide4_empty_button: "_Registrar mi primer rostro",
    slide4_ready_title: "¡Todo listo!",
    slide4_ready_body: "Tus rostros registrados ya están listos para desbloquear tu sesión y autorizar sudo.",
    slide4_ready_button: "_Continuar",
};

const PT_WELCOME: WelcomeMessages = WelcomeMessages {
    skip: "_Pular",
    previous_tooltip: "Anterior",
    next_tooltip: "Próximo",
    slide1_title: "Bem-vindo à Autenticação Facial",
    slide1_body: "Desbloqueie seu desktop Linux e autorize o sudo rapidamente usando sua câmera infravermelha.",
    slide2_title: "Reconhecimento infravermelho rápido e privado",
    slide2_body: "Seu sensor IR funciona até no escuro e mantém todos os dados biométricos apenas no seu PC.",
    slide3_title: "Gerencie até 5 rostos",
    slide3_body: "Salve perfis com apelidos (com ou sem óculos), ajuste a precisão e revogue qualquer rosto quando quiser.",
    slide4_empty_title: "Comece cadastrando seu primeiro rosto!",
    slide4_empty_body: "Olhe naturalmente para a câmera enquanto capturamos 5 quadros infravermelhos.",
    slide4_empty_button: "_Cadastrar primeiro rosto",
    slide4_ready_title: "Tudo pronto!",
    slide4_ready_body: "Seus rostos cadastrados já estão prontos para desbloquear sua sessão e autorizar o sudo.",
    slide4_ready_button: "_Continuar",
};

const ZH_WELCOME: WelcomeMessages = WelcomeMessages {
    skip: "跳过(_S)",
    previous_tooltip: "上一页",
    next_tooltip: "下一页",
    slide1_title: "欢迎使用人脸认证",
    slide1_body: "使用红外摄像头轻松解锁您的 Linux 桌面并授权 sudo。",
    slide2_title: "快速且私密的红外识别",
    slide2_body: "红外传感器在暗光下也能正常工作，所有生物特征数据仅保存在本机。",
    slide3_title: "最多管理 5 个人脸",
    slide3_body: "可保存带名称的配置（如戴眼镜/不戴眼镜），调节灵敏度并随时永久撤销。",
    slide4_empty_title: "从录入您的第一个人脸开始！",
    slide4_empty_body: "自然地看向摄像头，我们将快速采集 5 帧红外图像。",
    slide4_empty_button: "录入第一个人脸(_E)",
    slide4_ready_title: "一切就绪",
    slide4_ready_body: "您已录入的人脸可用于解锁会话和授权 sudo。",
    slide4_ready_button: "继续(_C)",
};

const RU_WELCOME: WelcomeMessages = WelcomeMessages {
    skip: "_Пропустить",
    previous_tooltip: "Назад",
    next_tooltip: "Далее",
    slide1_title: "Добро пожаловать в Распознавание лица",
    slide1_body: "Разблокируйте рабочий стол Linux и подтверждайте sudo с помощью ИК-камеры.",
    slide2_title: "Быстрое и приватное ИК-распознавание",
    slide2_body: "ИК-датчик работает даже в темноте, а все биометрические шаблоны хранятся только локально.",
    slide3_title: "До 5 сохранённых лиц",
    slide3_body: "Создавайте профили с названиями (например, в очках и без), настраивайте точность и отзывайте в любой момент.",
    slide4_empty_title: "Начните с регистрации первого лица!",
    slide4_empty_body: "Просто посмотрите на камеру — мы сделаем 5 быстрых инфракрасных снимков.",
    slide4_empty_button: "_Зарегистрировать лицо",
    slide4_ready_title: "Всё готово!",
    slide4_ready_body: "Ваши сохранённые лица готовы для разблокировки экрана и sudo.",
    slide4_ready_button: "_Продолжить",
};

const FR_WELCOME: WelcomeMessages = WelcomeMessages {
    skip: "_Ignorer",
    previous_tooltip: "Précédent",
    next_tooltip: "Suivant",
    slide1_title: "Bienvenue dans Authentification faciale",
    slide1_body: "Déverrouillez votre bureau Linux et autorisez sudo en un instant grâce à votre caméra infrarouge.",
    slide2_title: "Reconnaissance infrarouge rapide et privée",
    slide2_body: "Votre capteur IR fonctionne même dans le noir et conserve toutes vos données biométriques localement.",
    slide3_title: "Gérez jusqu’à 5 visages",
    slide3_body: "Enregistrez des profils nommés (avec ou sans lunettes), ajustez le seuil et révoquez un visage à tout moment.",
    slide4_empty_title: "Commencez par enregistrer votre premier visage !",
    slide4_empty_body: "Regardez naturellement la caméra pendant que nous capturons 5 images infrarouges.",
    slide4_empty_button: "_Enregistrer mon premier visage",
    slide4_ready_title: "Tout est prêt !",
    slide4_ready_body: "Vos visages enregistrés sont prêts pour votre session et sudo.",
    slide4_ready_button: "_Continuer",
};

const EN_ENROLL_DIALOG: EnrollDialogMessages = EnrollDialogMessages {
    title_enroll: "Enrolling Face",
    title_improve: "Improving Recognition",
    authorizing: "Waiting for administrator authorization…",
    look_at_camera: "Look straight at the IR camera…",
    position_face: "Center your face in front of the camera…",
    capturing_progress: "Capturing infrared frames…",
    done_enroll: "Face Enrolled!",
    done_improve: "Recognition Improved!",
    failed_title: "Could Not Complete Enrollment",
    close: "_Close",
    done_button: "_Done",
};

const ES_ENROLL_DIALOG: EnrollDialogMessages = EnrollDialogMessages {
    title_enroll: "Registrando rostro",
    title_improve: "Mejorando reconocimiento",
    authorizing: "Esperando autorización de administrador…",
    look_at_camera: "Mira de frente a la cámara infrarroja…",
    position_face: "Centra tu rostro frente a la cámara…",
    capturing_progress: "Capturando fotogramas infrarrojos…",
    done_enroll: "¡Rostro registrado!",
    done_improve: "¡Reconocimiento mejorado!",
    failed_title: "No se pudo completar el registro",
    close: "_Cerrar",
    done_button: "_Listo",
};

const PT_ENROLL_DIALOG: EnrollDialogMessages = EnrollDialogMessages {
    title_enroll: "Cadastrando rosto",
    title_improve: "Aprimorando reconhecimento",
    authorizing: "Aguardando autorização de administrador…",
    look_at_camera: "Olhe diretamente para a câmera infravermelha…",
    position_face: "Centralize seu rosto em frente à câmera…",
    capturing_progress: "Capturando quadros infravermelhos…",
    done_enroll: "Rosto cadastrado!",
    done_improve: "Reconhecimento aprimorado!",
    failed_title: "Não foi possível concluir o cadastro",
    close: "_Fechar",
    done_button: "_Concluir",
};

const ZH_ENROLL_DIALOG: EnrollDialogMessages = EnrollDialogMessages {
    title_enroll: "正在录入人脸",
    title_improve: "正在优化识别",
    authorizing: "等待管理员授权…",
    look_at_camera: "请正视红外摄像头…",
    position_face: "请将面部置于摄像头正中…",
    capturing_progress: "正在采集红外图像…",
    done_enroll: "人脸录入完成！",
    done_improve: "识别效果已优化！",
    failed_title: "无法完成录入",
    close: "关闭(_C)",
    done_button: "完成(_D)",
};

const RU_ENROLL_DIALOG: EnrollDialogMessages = EnrollDialogMessages {
    title_enroll: "Регистрация лица",
    title_improve: "Улучшение распознавания",
    authorizing: "Ожидание подтверждения администратора…",
    look_at_camera: "Смотрите прямо в ИК-камеру…",
    position_face: "Расположите лицо по центру перед камерой…",
    capturing_progress: "Захват инфракрасных кадров…",
    done_enroll: "Лицо зарегистрировано!",
    done_improve: "Распознавание улучшено!",
    failed_title: "Не удалось завершить регистрацию",
    close: "_Закрыть",
    done_button: "_Готово",
};

const FR_ENROLL_DIALOG: EnrollDialogMessages = EnrollDialogMessages {
    title_enroll: "Enregistrement du visage",
    title_improve: "Amélioration de la reconnaissance",
    authorizing: "En attente d’autorisation administrateur…",
    look_at_camera: "Regardez directement la caméra infrarouge…",
    position_face: "Centrez votre visage devant la caméra…",
    capturing_progress: "Capture des images infrarouges…",
    done_enroll: "Visage enregistré !",
    done_improve: "Reconnaissance améliorée !",
    failed_title: "Échec de l’enregistrement",
    close: "_Fermer",
    done_button: "_Terminer",
};

impl Locale {
    pub fn messages(self) -> Messages {
        match self {
            Locale::En => EN_MESSAGES,
            Locale::Es => ES_MESSAGES,
            Locale::Pt => PT_MESSAGES,
            Locale::Zh => ZH_MESSAGES,
            Locale::Ru => RU_MESSAGES,
            Locale::Fr => FR_MESSAGES,
        }
    }

    pub fn gui_messages(self) -> GuiMessages {
        match self {
            Locale::En => EN_GUI,
            Locale::Es => ES_GUI,
            Locale::Pt => PT_GUI,
            Locale::Zh => ZH_GUI,
            Locale::Ru => RU_GUI,
            Locale::Fr => FR_GUI,
        }
    }

    pub fn welcome_messages(self) -> WelcomeMessages {
        match self {
            Locale::En => EN_WELCOME,
            Locale::Es => ES_WELCOME,
            Locale::Pt => PT_WELCOME,
            Locale::Zh => ZH_WELCOME,
            Locale::Ru => RU_WELCOME,
            Locale::Fr => FR_WELCOME,
        }
    }

    pub fn enroll_dialog_messages(self) -> EnrollDialogMessages {
        match self {
            Locale::En => EN_ENROLL_DIALOG,
            Locale::Es => ES_ENROLL_DIALOG,
            Locale::Pt => PT_ENROLL_DIALOG,
            Locale::Zh => ZH_ENROLL_DIALOG,
            Locale::Ru => RU_ENROLL_DIALOG,
            Locale::Fr => FR_ENROLL_DIALOG,
        }
    }

    /// Localized default alias for a newly enrolled face (e.g. `"Face 1"`,
    /// `"Rostro 1"`).
    pub fn default_face_alias(self, number: u32) -> String {
        let prefix = self.gui_messages().default_face_prefix;
        format!("{prefix} {number}")
    }

    /// Parse a POSIX locale tag such as `"es_CO.UTF-8"`, `"pt-BR"`, or `"fr"`.
    /// Returns `None` for empty, `"C"`, `"POSIX"`, or unsupported languages.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let trimmed = tag.trim().trim_matches('"').trim_matches('\'');
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("C")
            || trimmed.starts_with("C.")
            || trimmed.eq_ignore_ascii_case("POSIX")
        {
            return None;
        }
        let primary = trimmed
            .split(['.', '@', '_', '-', ':'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match primary.as_str() {
            "en" => Some(Locale::En),
            "es" => Some(Locale::Es),
            "pt" => Some(Locale::Pt),
            "zh" => Some(Locale::Zh),
            "ru" => Some(Locale::Ru),
            "fr" => Some(Locale::Fr),
            _ => None,
        }
    }

    /// Detect the active locale from standard environment variables, falling
    /// back to `/etc/locale.conf` (important under `sudo` / `pam_exec`, which
    /// often strip `LANG` from the environment) and finally to English.
    pub fn detect() -> Self {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(val) = env::var(var) {
                if let Some(locale) = parse_locale_list(&val) {
                    return locale;
                }
            }
        }
        if let Ok(contents) = fs::read_to_string("/etc/locale.conf") {
            if let Some(locale) = parse_locale_conf(&contents) {
                return locale;
            }
        }
        Locale::En
    }
}

fn parse_locale_list(value: &str) -> Option<Locale> {
    value.split(':').find_map(Locale::from_tag)
}

fn parse_locale_conf(contents: &str) -> Option<Locale> {
    for key in ["LC_ALL=", "LC_MESSAGES=", "LANG="] {
        for line in contents.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            if let Some(val) = line.strip_prefix(key) {
                if let Some(locale) = Locale::from_tag(val) {
                    return Some(locale);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_locale_tags() {
        assert_eq!(Locale::from_tag("en_US.UTF-8"), Some(Locale::En));
        assert_eq!(Locale::from_tag("es_CO.UTF-8"), Some(Locale::Es));
        assert_eq!(Locale::from_tag("pt_BR.UTF-8"), Some(Locale::Pt));
        assert_eq!(Locale::from_tag("zh_CN.UTF-8"), Some(Locale::Zh));
        assert_eq!(Locale::from_tag("ru_RU.UTF-8"), Some(Locale::Ru));
        assert_eq!(Locale::from_tag("fr_FR.UTF-8"), Some(Locale::Fr));
        assert_eq!(Locale::from_tag("\"es_ES.UTF-8\""), Some(Locale::Es));
    }

    #[test]
    fn ignores_posix_and_unknown_tags() {
        assert_eq!(Locale::from_tag(""), None);
        assert_eq!(Locale::from_tag("C"), None);
        assert_eq!(Locale::from_tag("C.UTF-8"), None);
        assert_eq!(Locale::from_tag("POSIX"), None);
        assert_eq!(Locale::from_tag("de_DE.UTF-8"), None);
    }

    #[test]
    fn parses_language_fallback_list() {
        assert_eq!(parse_locale_list("de_DE:pt_BR:en_US"), Some(Locale::Pt));
        assert_eq!(parse_locale_list("ja_JP:C"), None);
    }

    #[test]
    fn parses_etc_locale_conf() {
        let conf = "# system locale\nLANG=\"es_CO.UTF-8\"\n";
        assert_eq!(parse_locale_conf(conf), Some(Locale::Es));

        let override_conf = "LANG=en_US.UTF-8\nLC_MESSAGES=fr_FR.UTF-8\n";
        assert_eq!(parse_locale_conf(override_conf), Some(Locale::Fr));
    }

    #[test]
    fn formats_default_face_aliases() {
        assert_eq!(Locale::En.default_face_alias(1), "Face 1");
        assert_eq!(Locale::Es.default_face_alias(2), "Rostro 2");
        assert_eq!(Locale::Pt.default_face_alias(3), "Rosto 3");
        assert_eq!(Locale::Zh.default_face_alias(4), "人脸 4");
        assert_eq!(Locale::Ru.default_face_alias(5), "Лицо 5");
        assert_eq!(Locale::Fr.default_face_alias(1), "Visage 1");
    }
}
