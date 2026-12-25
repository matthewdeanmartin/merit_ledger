"""Metadata for merit_ledger."""

__all__ = [
    "__credits__",
    "__dependencies__",
    "__description__",
    "__keywords__",
    "__license__",
    "__readme__",
    "__requires_python__",
    "__status__",
    "__title__",
    "__version__",
]

__title__ = "merit_ledger"
__version__ = "0.1.0"
__description__ = "Keep track of your merit. A Chinese Mahayana Buddhist practice from 1000 years ago."
__readme__ = "README.md"
__credits__ = [{"name": "Matthew Dean Martin", "email": "matthewdeanmartin@gmail.com"}]
__keywords__ = ["merit_ledger"]
__license__ = "MIT"
__requires_python__ = ">=3.11"
__status__ = "3 - Alpha"
__dependencies__ = [
    "fastapi>=0.139.0",
    "httpx2>=2.0,<3",
    "platformdirs>=4.10.0",
    "pydantic>=2.13.4",
    "pygame-ce>=2.5.7",
    "uvicorn>=0.50.0",
]
