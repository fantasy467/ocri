use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct ProviderField {
    pub key: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub secret: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProviderGuide {
    pub id: &'static str,
    pub name: &'static str,
    /// no_key / free_tier / paid / local
    pub billing: &'static str,
    pub free_tier: &'static str,
    /// 注册/领取凭证的页面；本地或免 Key 服务为空
    pub register_url: &'static str,
    pub setup_hint: &'static str,
    pub fields: Vec<ProviderField>,
    /// 是否为 OCR 服务
    pub ocr: bool,
}

fn f(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    secret: bool,
) -> ProviderField {
    ProviderField {
        key,
        label,
        placeholder,
        secret,
    }
}

/// 设置页用：OCR 服务目录（内置 + 自定义），包含免费额度与注册引导。
pub fn ocr_providers() -> Vec<ProviderGuide> {
    vec![
        ProviderGuide {
            id: "system", name: "Windows 系统 OCR", billing: "local", ocr: true,
            free_tier: "完全免费、离线、无限次；中文需系统安装中文 OCR 语言包",
            register_url: "", setup_hint: "无需配置，开箱即用；默认启用。",
            fields: vec![],
        },
        ProviderGuide {
            id: "tesseract", name: "Tesseract 本地 OCR", billing: "local", ocr: true,
            free_tier: "完全免费、离线、无限次；完整版已内置；精简版在软件内下载约5.9MB轻量离线包（解压约14.4MB）",
            register_url: "",
            setup_hint: "完整版已内置，直接选择即可；精简版请在「设置 → OCR 识别 → 离线 OCR 引擎包」下载 Tesseract 轻量版（含 chi_sim 与 eng 模型），也可自行安装 Tesseract 并加入 PATH。",
            fields: vec![f("language", "语言包（可选）", "默认 chi_sim+eng（离线包仅含简体中文/英文）", false)],
        },
        ProviderGuide {
            id: "rapidocr", name: "RapidOCR 增强识别（PP-OCRv5）", billing: "local", ocr: true,
            free_tier: "完全免费、离线；完整版已内置；精简版在软件内下载约21MB增强包（解压约34.1MB）",
            register_url: "",
            setup_hint: "完整版已内置，直接选择即可；精简版请在「设置 → OCR 识别 → 离线 OCR 引擎包」下载 RapidOCR 增强版；PP-OCRv5 mobile 中英混排识别效果最好，无需填写参数。",
            fields: vec![],
        },
        ProviderGuide {
            id: "ocr_space", name: "OCR.space", billing: "free_tier", ocr: true,
            free_tier: "免费 Key：25,000 次/月，约 500 次/天/IP，单图≤1MB，支持中英文等 33 种语言",
            register_url: "https://ocr.space/ocrapi/freekey",
            setup_hint: "打开注册页填写邮箱，几秒后邮箱收到 API Key，粘贴到下方即可。",
            fields: vec![f("apiKey", "API Key", "邮箱收到的免费 API Key", true)],
        },
        ProviderGuide {
            id: "baidu", name: "百度 OCR 通用版", billing: "free_tier", ocr: true,
            free_tier: "实名后约 1000 次/月；未实名额度较少",
            register_url: "https://console.bce.baidu.com/ai/#/ai/ocr/overview/index",
            setup_hint: "登录百度智能云 → 文字识别 → 创建应用 → 复制 API Key（client_id）与 Secret Key（client_secret）；再到控制台领取免费资源包。",
            fields: vec![
                f("client_id", "API Key（client_id）", "百度智能云应用 API Key", false),
                f("client_secret", "Secret Key（client_secret）", "百度智能云应用 Secret Key", true),
            ],
        },
        ProviderGuide {
            id: "baidu_accurate", name: "百度 OCR 高精度版", billing: "free_tier", ocr: true,
            free_tier: "实名后约 1000 次/月，精度更高",
            register_url: "https://console.bce.baidu.com/ai/#/ai/ocr/overview/index",
            setup_hint: "与百度 OCR 通用版共用同一个应用凭证；复制 API Key 与 Secret Key 即可。",
            fields: vec![
                f("client_id", "API Key（client_id）", "百度智能云应用 API Key", false),
                f("client_secret", "Secret Key（client_secret）", "百度智能云应用 Secret Key", true),
            ],
        },
        ProviderGuide {
            id: "tencent_accurate", name: "腾讯云 OCR 高精度版", billing: "free_tier", ocr: true,
            free_tier: "开通后每月 1000 次免费（多接口共享），中文识别强",
            register_url: "https://console.cloud.tencent.com/ocr",
            setup_hint: "登录腾讯云 → 文字识别控制台 → 开通服务 → 访问管理创建密钥，填写 SecretId 与 SecretKey；免费资源包每月 1 号自动发放。",
            fields: vec![
                f("secret_id", "SecretId", "腾讯云访问管理 SecretId", false),
                f("secret_key", "SecretKey", "腾讯云访问管理 SecretKey", true),
            ],
        },
        ProviderGuide {
            id: "aliyun_ocr", name: "阿里云 OCR 通用文字识别", billing: "free_tier", ocr: true,
            free_tier: "通用文字识别等接口 200 次/月免费",
            register_url: "https://ocr.console.aliyun.com/",
            setup_hint: "登录阿里云 OCR 控制台开通服务，再到 RAM 控制台创建 AccessKey，填写 AccessKey ID 与 AccessKey Secret。",
            fields: vec![
                f("access_key_id", "AccessKey ID", "阿里云 AccessKey ID", false),
                f("access_key_secret", "AccessKey Secret", "阿里云 AccessKey Secret", true),
            ],
        },
        ProviderGuide {
            id: "azure_vision", name: "Azure AI Vision Read", billing: "free_tier", ocr: true,
            free_tier: "F0 免费层 5000 次/月；单图≤4MB",
            register_url: "https://portal.azure.com/",
            setup_hint: "在 Azure 门户创建 Computer Vision 资源并选 F0 免费层 → 在「密钥和终结点」复制终结点 Endpoint 与 Key。",
            fields: vec![
                f("endpoint", "Endpoint", "https://xxx.cognitiveservices.azure.com", false),
                f("apiKey", "API Key", "Azure Computer Vision Key", true),
            ],
        },
        ProviderGuide {
            id: "google_vision", name: "Google Cloud Vision", billing: "free_tier", ocr: true,
            free_tier: "前 1000 单元/月免费，需开通结算账号",
            register_url: "https://console.cloud.google.com/apis/library/vision.googleapis.com",
            setup_hint: "创建 Google Cloud 项目并启用 Cloud Vision API，在「凭据」里创建 API Key；需绑定结算账号才能使用免费额度。",
            fields: vec![f("apiKey", "API Key", "Google Cloud API Key", true)],
        },
        ProviderGuide {
            id: "custom_openai_vision", name: "自定义视觉 OCR（OpenAI 兼容）", billing: "custom", ocr: true,
            free_tier: "取决于你选择的服务商；可接智谱 GLM-4V、Qwen-VL、OpenAI、Gemini 兼容端点、OpenRouter 免费视觉模型等",
            register_url: "",
            setup_hint: "填写任意 OpenAI 兼容接口的 Base URL、API Key 与模型名即可；提示词已内置，可自行修改。",
            fields: vec![
                f("baseUrl", "Base URL", "https://api.openai.com/v1", false),
                f("apiKey", "API Key", "服务商 API Key", true),
                f("model", "模型名", "如 gpt-4o-mini / glm-4v-flash / qwen-vl-plus", false),
                f("prompt", "识别提示词（可选）", "留空使用内置提示词", false),
            ],
        },
        ProviderGuide {
            id: "custom_http_ocr", name: "自定义 HTTP OCR", billing: "custom", ocr: true,
            free_tier: "取决于你的接口/自建服务",
            register_url: "",
            setup_hint: "适配任意 HTTP OCR 接口：Body 模板支持 {{image_base64}}、{{image_base64_raw}}、{{api_key}}、{{language}}；响应文本路径用点号，如 data.text 或 result.0.words。",
            fields: vec![
                f("url", "接口 URL", "https://example.com/ocr", false),
                f("apiKey", "API Key（可选）", "自动作为 Bearer Token", true),
                f("bodyTemplate", "Body 模板（可选）", "{\"image\":\"{{image_base64}}\"}", false),
                f("textPath", "响应文本路径（可选）", "如 data.text", false),
            ],
        },
    ]
}

/// 设置页用：翻译服务目录（免 Key 默认 + 需注册/Key + 自定义）。
pub fn translate_providers() -> Vec<ProviderGuide> {
    vec![
        ProviderGuide { id: "google", name: "谷歌翻译", billing: "no_key", ocr: false, free_tier: "免 Key、免费（非官方网页接口，可能受网络风控）", register_url: "", setup_hint: "开箱即用，默认启用；可直接填写自定义可用域名。", fields: vec![f("custom_url", "自定义地址（可选）", "https://translate.google.com", false)] },
        ProviderGuide { id: "bing", name: "微软翻译", billing: "no_key", ocr: false, free_tier: "免 Key、免费（微软 Edge 翻译接口）", register_url: "", setup_hint: "开箱即用，默认启用。", fields: vec![] },
        ProviderGuide { id: "lingva", name: "Lingva / 备用翻译", billing: "no_key", ocr: false, free_tier: "免 Key；优先 Lingva 自定义实例，不可用时自动回退免 Key 备用端点", register_url: "", setup_hint: "开箱即用，默认启用；可填自建 Lingva 实例地址，否则自动回退 Google / 微软免 Key 接口。", fields: vec![f("custom_url", "自定义实例（可选）", "https://lingva.ml", false)] },
        ProviderGuide { id: "ecdict", name: "ECDICT 英汉词典", billing: "no_key", ocr: false, free_tier: "免 Key；英汉词典释义，查不到词条时回退免 Key 翻译", register_url: "", setup_hint: "开箱即用，默认启用；词典数据来自免 Key 在线英汉接口。", fields: vec![] },
        ProviderGuide { id: "deepl", name: "DeepL", billing: "free_tier", ocr: false, free_tier: "DeepL API Free 每月 50 万字符免费", register_url: "https://www.deepl.com/pro-api", setup_hint: "注册 DeepL API Free 后在账户页复制 Authentication Key，填入 API Key。", fields: vec![f("apiKey", "API Key", "DeepL Authentication Key", true)] },
        ProviderGuide { id: "baidu", name: "百度翻译", billing: "free_tier", ocr: false, free_tier: "有免费额度（以百度翻译开放平台为准）", register_url: "https://fanyi-api.baidu.com/", setup_hint: "注册百度翻译开放平台 → 管理控制台 → 创建应用 → 复制 APP ID 与密钥。", fields: vec![f("appid", "APP ID", "百度翻译应用 APP ID", false), f("key", "密钥", "百度翻译应用密钥", true)] },
        ProviderGuide { id: "tencent", name: "腾讯翻译君", billing: "free_tier", ocr: false, free_tier: "每月有免费字符额度（以腾讯云控制台为准）", register_url: "https://console.cloud.tencent.com/tmt", setup_hint: "开通腾讯云机器翻译，到访问管理创建 SecretId / SecretKey。", fields: vec![f("secret_id", "SecretId", "腾讯云 SecretId", false), f("secret_key", "SecretKey", "腾讯云 SecretKey", true)] },
        ProviderGuide { id: "alibaba", name: "阿里翻译", billing: "free_tier", ocr: false, free_tier: "每月有免费额度（以阿里云控制台为准）", register_url: "https://mt.console.aliyun.com/", setup_hint: "开通阿里云机器翻译，填写 AccessKey ID / AccessKey Secret。", fields: vec![f("access_key_id", "AccessKey ID", "阿里云 AccessKey ID", false), f("access_key_secret", "AccessKey Secret", "阿里云 AccessKey Secret", true)] },
        ProviderGuide { id: "volcengine", name: "火山翻译", billing: "free_tier", ocr: false, free_tier: "每月有免费额度（以火山引擎控制台为准）", register_url: "https://console.volcengine.com/translate", setup_hint: "开通火山引擎机器翻译，填写 AccessKey ID / Secret Access Key。", fields: vec![f("access_key_id", "AccessKey ID", "火山引擎 AccessKey ID", false), f("secret_access_key", "Secret AccessKey", "火山引擎 Secret AccessKey", true)] },
        ProviderGuide { id: "youdao", name: "有道翻译", billing: "free_tier", ocr: false, free_tier: "有免费额度（以有道智云控制台为准）", register_url: "https://ai.youdao.com/", setup_hint: "注册有道智云 → 创建应用 → 填写 appKey 与 appSecret。", fields: vec![f("appKey", "appKey", "有道应用 appKey", false), f("appSecret", "appSecret", "有道应用 appSecret", true)] },
        ProviderGuide { id: "niutrans", name: "小牛翻译", billing: "free_tier", ocr: false, free_tier: "注册赠送免费字符额度", register_url: "https://niutrans.com/", setup_hint: "注册小牛翻译开放平台，复制 API Key。", fields: vec![f("apiKey", "API Key", "小牛翻译 API Key", true)] },
        ProviderGuide { id: "caiyun", name: "彩云小译", billing: "free_tier", ocr: false, free_tier: "有免费额度（以彩云控制台为准）", register_url: "https://dashboard.caiyunapp.com/", setup_hint: "注册彩云小译，复制令牌 token。", fields: vec![f("token", "Token", "彩云 token", true)] },
        ProviderGuide { id: "chatglm", name: "智谱 AI", billing: "custom", ocr: false, free_tier: "以智谱开放平台模型价格/免费模型为准", register_url: "https://open.bigmodel.cn/", setup_hint: "在智谱开放平台创建 API Key（格式 id.secret），填写 apiKey 与模型名；提示词已内置。", fields: vec![f("apiKey", "API Key", "智谱 API Key", true), f("model", "模型名", "如 glm-4.7-flash", false)] },
        ProviderGuide { id: "geminipro", name: "Gemini", billing: "custom", ocr: false, free_tier: "以 Google AI Studio 当前免费额度为准", register_url: "https://aistudio.google.com/app/apikey", setup_hint: "打开 Google AI Studio 创建 API Key，填写 apiKey 与模型名；提示词已内置。", fields: vec![f("apiKey", "API Key", "Gemini API Key", true), f("model", "模型名", "如 gemini-3.5-flash-lite", false)] },
        ProviderGuide { id: "openai", name: "OpenAI 兼容", billing: "custom", ocr: false, free_tier: "取决于服务商；可接 OpenAI、DeepSeek、OpenRouter 免费模型、SiliconFlow、本地 Ollama 等", register_url: "https://platform.openai.com/api-keys", setup_hint: "填写 Base URL、API Key 和模型名；OpenRouter/SiliconFlow 等直接改 Base URL 即可；提示词已内置。", fields: vec![f("requestPath", "Base URL", "https://api.openai.com/v1", false), f("apiKey", "API Key", "服务商 API Key", true), f("model", "模型名", "如 gpt-4o-mini", false)] },
    ]
}
